// Browser-only mock backend, used when the UI runs outside Tauri
// (`npm run dev` in a normal browser) so the interface can be developed and
// reviewed without the Rust side. Never loaded inside the app.
import type {
  ArtChoice,
  CloudOnlyView,
  Found,
  GameView,
  OtherInstall,
  OtherSave,
  Outcome,
  Overview,
  PlatformMarks,
  PlayerSaves,
  PlaytimeDevice,
  PlaytimeSummary,
  SaveFormat,
  SnapshotSummary,
  StatusReport,
  SyncDevice,
  SyncRow,
  SyncVersion,
  SteamCloudApp,
  SteamCloudDone,
  SteamCloudStatus,
  TrashedSnapshot,
  UnsentSave,
  UploadResult,
} from "./api";
import type { PlacesBefore, Unplaced } from "./bindings";
import type {
  AccountInfo,
  AdapterInfo,
  CloudGame,
  CloudGameInfo,
  CloudLibrary,
  CollectionsInSteam,
  CollectionStats,
  CollectionsView,
  CollectionsWhen,
  DeviceGames,
  DeviceInfo,
  DirListing,
  Added,
  EpicStatus,
  XboxDeviceCode,
  XboxStatus,
  EmulatorEntry,
  EmulatorHere,
  EmulatorView,
  EmuTitle,
  EntryPatch,
  Probe,
  Gallery,
  GameFolder,
  GamePatch,
  PlatformFind,
  PlatformView,
  HandheldInfo,
  ImportItem,
  ImportProgress,
  HandheldMode,
  DeckyInstalled,
  LaunchInfo,
  ReportDraft,
  ReportKind,
  GameDevices,
  GameSync,
  LocalFiles,
  MigrateReport,
  NewerVersion,
  NxStatus,
  Onboarding,
  OpenListInfo,
  OtherSaves,
  SaveCandidate,
  SaveFolders,
  SaveSource,
  SaveSources,
  SaveTitle,
  ScreenshotReport,
  Settings,
  SettingsPatch,
  SgdbGame,
  SgdbImage,
  SgdbStatus,
  ShortcutView,
  SnapshotList,
  SnapshotMeta,
  SteamAccounts,
  SteamAddResult,
  SteamArtOutcome,
  SteamArtState,
  SteamPluginInstall,
  SteamPluginStatus,
  SyncFolder,
  MigrationBlocker,
  MigrationRequest,
  MigrationReport,
  KeptConversion,
  TransferItem,
  TransferPlan,
  UpdateInfo,
} from "./bindings";
import { mockEventName } from "./useTauriEvent";

/** The big screen's file browser on a sample Steam Deck: home, an SD card and a few folders. */
const BROWSE_TREE: Record<string, Array<[string, boolean]>> = {
  "/home/deck": [
    ["Applications", true],
    ["Desktop", true],
    ["Downloads", true],
    ["Emulation", true],
    ["Games", true],
  ],
  "/home/deck/Applications": [
    ["Eden.AppImage", false],
    ["Ryubing.AppImage", false],
  ],
  "/home/deck/Emulation": [
    ["roms", true],
    ["saves", true],
    ["tools", true],
  ],
  "/home/deck/Emulation/tools": [
    ["Eden", true],
    ["PPSSPP", true],
  ],
  "/home/deck/Games": [
    ["Celeste", true],
    ["Hollow Knight", true],
    ["Some Indie", true],
  ],
  "/home/deck/Games/Celeste": [
    ["Content", true],
    ["Celeste.exe", false],
  ],
  "/home/deck/Games/Hollow Knight": [
    ["hollow_knight_Data", true],
    ["hollow_knight.exe", false],
  ],
  "/home/deck/Games/Some Indie": [
    ["SomeIndie_Data", true],
    ["SomeIndie.exe", false],
  ],
  "/run/media/deck/SD": [
    ["Emulation", true],
    ["Ludonimbus", true],
    ["steamapps", true],
  ],
};

function mockBrowse(path: string | null, exts: string[] | null): DirListing {
  const at = path ?? "/home/deck";
  const entries = (BROWSE_TREE[at] ?? [])
    .filter(([name, dir]) => dir || (exts !== null && (exts.includes("*") || exts.some((e) => name.toLowerCase().endsWith(`.${e.toLowerCase()}`)))))
    .map(([name, dir]) => ({ name, path: `${at === "/" ? "" : at}/${name}`, dir }));
  const parent = at === "/" ? null : at.slice(0, at.lastIndexOf("/")) || "/";
  return {
    path: at,
    parent,
    entries,
    more: false,
    places: [
      { label: L("主文件夹", "Home"), path: "/home/deck" },
      { label: "SD", path: "/run/media/deck/SD" },
      { label: "/", path: "/" },
    ],
  };
}

/** A stand-in for the app's QR codes (commands/bigscreen.rs): a pattern made from the text, not a readable code. */
function mockQr(text: string): string {
  let h = 0;
  for (const ch of text) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  const n = 21;
  const cells: string[] = [];
  for (let y = 0; y < n; y++)
    for (let x = 0; x < n; x++) {
      const finder = (x < 7 && y < 7) || (x >= n - 7 && y < 7) || (x < 7 && y >= n - 7);
      const ring = finder && (x % (n - 7) === 0 || x % (n - 7) === 6 || y % (n - 7) === 0 || y % (n - 7) === 6 || (x % (n - 7) >= 2 && x % (n - 7) <= 4 && y % (n - 7) >= 2 && y % (n - 7) <= 4));
      h = (h * 1103515245 + 12345) >>> 0;
      if (finder ? ring : (h >>> 16) % 2 === 0) cells.push(`<rect x="${x + 2}" y="${y + 2}" width="1" height="1"/>`);
    }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${n + 4} ${n + 4}" width="240" height="240"><rect width="100%" height="100%" fill="#fff"/><g fill="#000">${cells.join("")}</g></svg>`;
}

// Sample data in the preview's language (?lang=, the saved choice, or the browser's).
const mockLang = (() => {
  const fromUrl = new URLSearchParams(location.search).get("lang");
  let saved: string | null = null;
  try {
    saved = localStorage.getItem("ln.lang");
  } catch {
    /* ignore */
  }
  const pref = fromUrl ?? saved ?? "system";
  if (pref === "en" || pref === "zh-CN") return pref;
  return (navigator.language ?? "").toLowerCase().startsWith("zh") ? "zh-CN" : "en";
})();
const L = (zh: string, en: string) => (mockLang === "en" ? en : zh);

// ?scene=… (docs screenshots) adjusts the sample data to the screen shown.
const mockScene = new URLSearchParams(location.search).get("scene") ?? "";
/** Steam's playtime of the sample shortcut was put back (`steam_playtime_restore`). */
let mockPlaytimeRestored = false;
// The library's own samples: versions of one game played on different stores, a Steam game set to 「不备份」.
const libraryExtras = !mockScene || mockScene.startsWith("library") || ["game-not-backed-up", "game-current-version"].includes(mockScene);
const noCloudScene = ["settings-cloud", "settings-cloud-quark", "guide-welcome", "guide-cloud", "handheld-guide", "handheld-cloud"].includes(mockScene);
// The first-run guide on a fresh PC: nothing in the library until the guide adds it. Its
// second-device scenes connect to a cloud that has games already (see `guideCloud`).
const guideScene = mockScene.startsWith("guide-");
const secondDeviceScene = ["guide-games", "guide-take", "guide-joined"].includes(mockScene);
/** The big screen asks about a newer version (handheld/Updates.tsx): the app with its Decky plugin, the plugin alone (`-plugin`), or a Flatpak, which can't install it (`-flatpak`). */
const updateScene = mockScene.startsWith("handheld-update") ? mockScene.slice("handheld-update".length) || "app" : null;
/** The Decky plugin there, where one is, and the one the app carries (`?updated`: the app is a newer one since). */
let mockPlugin = "1.0.2";
const mockBundled = new URLSearchParams(location.search).has("updated") ? "1.1.1" : "1.1.0";
const mockNotes = [
  "### 中文",
  "",
  "- Steam Deck 游戏模式里不再一直提示「找不到保存的 WebDAV 密码」：在桌面模式里填的密码和登录，游戏模式也能用了。",
  "- 开着会检查 HTTPS 的杀毒软件时，不再报 UnknownIssuer：系统信任的证书，Ludonimbus 也信任。用自己的根证书的 NAS 和公司网络同理。",
  "- InfiniCloud（原 TeraCLOUD）：连接测试通过、同步却说没有这个文件夹的读写权限（403），修好了。",
  "- 游戏页能看到存档在哪个文件夹，也能打开它、重新选它。",
  "",
  "### English",
  "",
  '- Steam Deck: Game Mode no longer keeps saying "The saved WebDAV password is missing": passwords and sign-ins entered in Desktop Mode work in Game Mode too.',
  "- No more UnknownIssuer with an antivirus that scans HTTPS: Ludonimbus trusts the certificates the system trusts. The same goes for a NAS or company network with its own root certificate.",
  "- InfiniCloud (formerly TeraCLOUD): syncing no longer says the account can't write the folder (403) after the connection test passed.",
  "- A game's page shows the folder its saves are in, opens it, and lets you pick it again.",
].join("\n");

// Steam plugin installed in this preview session (Settings and the first-run guide).
let steamPluginOn = false;

const now = Date.now();
const ago = (min: number) => new Date(now - min * 60000).toISOString();
const art = (appid: number, kind: string) => `/mock-art/${appid}${kind}`;

function snap(id: string, min: number, device: string, trigger: SnapshotSummary["trigger"], size: number, files: number, extra: Partial<SnapshotSummary> = {}): SnapshotSummary {
  return {
    id,
    parent: null,
    deviceId: device === "DESKTOP-MAIN" ? "d-mock" : "d-laptop",
    deviceName: device,
    createdAt: ago(min),
    trigger,
    contentHash: id,
    totalSize: size,
    fileCount: files,
    comment: "",
    locked: false,
    ...extra,
  };
}

const snapshots: Record<string, SnapshotSummary[]> = {
  // Branched (the branch tree): the handheld played on from the Water Temple backup, and later this PC
  // went back to that backup for another route; the progress it replaced is kept beside the history.
  "zelda-oot-longshot": [
    snap("01OOT5", 35, "DESKTOP-MAIN", "auto-exit", 1258291, 14, { installedVersion: "1.2.2", parent: "01OOT3" }),
    snap("01OOT4", 60 * 26, "GPD-Win-Mini", "auto-exit", 1240000, 14, { parent: "01OOT3" }),
    snap("01OOT3", 60 * 50, "DESKTOP-MAIN", "manual", 1100000, 12, { comment: L("进入水之神殿前", "Before the Water Temple"), locked: true, parent: "01OOT1" }),
    snap("01OOT2", 60 * 75, "DESKTOP-MAIN", "pre-restore", 1090000, 12, { parent: "01OOT1" }),
    snap("01OOT1", 60 * 24 * 4, "DESKTOP-MAIN", "auto-exit", 800000, 10, { parent: "01OOT0" }),
  ],
  "fe-fortunes-weave": [snap("01FE2", 60 * 3, "DESKTOP-MAIN", "auto-exit", 56422, 4, { gameVersion: "0.2.7" }), snap("01FE1", 60 * 30, "DESKTOP-MAIN", "auto-exit", 40100, 3)],
  "bloodborne-lantern": [snap("01BB2", 60 * 5, "GPD-Win-Mini", "auto-exit", 15309618, 16), snap("01BB1", 60 * 48, "DESKTOP-MAIN", "auto-exit", 15309618, 16)],
  "slay-the-spire": [snap("01STS2", 60 * 2, "DESKTOP-MAIN", "auto-exit", 48200, 6, { platform: "pc:steam" }), snap("01STS1", 60 * 28, "DESKTOP-MAIN", "auto-exit", 47100, 6, { platform: "pc:steam" })],
  hades: [snap("01HAD2", 60 * 4, "Steam Deck", "auto-exit", 2310000, 5), snap("01HAD1", 60 * 52, "DESKTOP-MAIN", "auto-exit", 2290000, 5)],
  // Two store versions on one save line: the newest of each comes first.
  celeste: [
    snap("01CE4", 50, "DESKTOP-MAIN", "auto-exit", 6210, 3, { playtime: 12.5 * 3600 }),
    snap("01CE3", 60 * 5, "LAPTOP", "auto-exit", 6100, 3, { platform: "pc:xbox" }),
    snap("01CE2", 60 * 30, "DESKTOP-MAIN", "manual", 5900, 3, { comment: L("第七章之前", "Before chapter 7"), locked: true }),
    snap("01CE1", 60 * 72, "LAPTOP", "auto-exit", 5040, 3, { platform: "pc:xbox" }),
    snap("01CE0", 60 * 96, "DESKTOP-MAIN", "auto-exit", 4800, 3),
  ],
  // The PC saved the newest with a newer game than the emulator's (see STARDEW_NX).
  "ryujinx-0100e65002bb8000": [
    snap("01SDV2", 60 * 2, "DESKTOP-MAIN", "auto-exit", 412000, 4, { platform: "pc", gameVersion: "1.6.15" }),
    snap("01SDV1", 60 * 26, "Steam Deck", "auto-exit", 398000, 4, { platform: "emu:ryujinx", gameVersion: "1.6.8" }),
  ],
};

// Played on the Xbox app, to send to its Steam version (`mockInstalls`); not in the docs screenshots.
if (!mockScene) snapshots["doom-eternal"] = [snap("01DOOM1", 90, "DESKTOP-MAIN", "auto-exit", 2140000, 12, { platform: "pc:xbox" })];
// Versions missing a content pack (not in the docs screenshots): Slay the Spire's newest one, from the laptop,
// is marked incomplete; one of its older ones was let go for it. Hades has a version this PC couldn't upload complete.
const unsent: Record<string, UnsentSave[]> = {};
if (!mockScene) {
  snapshots["slay-the-spire"].unshift(snap("01STS3", 40, "LAPTOP", "auto-exit", 49100, 6, { incomplete: true }));
  unsent.hades = [{ id: "01HADX", createdAt: ago(60 * 30), totalSize: 2304000, fileCount: 5, platform: "pc:steam", at: ago(12) }];
}

// What each game's saves are made on, and how the app shows that (the logo
// is the program's own icon when this PC has it).
const mockPlatforms: Record<string, string> = { "ryujinx-01007ef00011e000": "emu:ryujinx", "ryujinx-0100e65002bb8000": "emu:ryujinx", "cemu-botw": "emu:cemu", "dolphin-gale01": "emu:dolphin", "celeste-steam": "pc:steam", "zelda-oot-longshot": "recomp:longshot", "fe-fortunes-weave": "recomp:fefw", "bloodborne-lantern": "emu:shadps4", "doom-eternal": "pc:xbox", "slay-the-spire": "pc:steam", hades: "pc:steam" };
/** The Xbox account (Settings → Accounts, commands/accounts.rs): signed in in the scene that shows it. */
const mockXbox: XboxStatus = {
  available: true,
  account: mockScene === "settings-accounts" ? { gamertag: "NimbusPlayer", xuid: "2535400000000000" } : null,
  fetchedAt: mockScene === "settings-accounts" ? ago(42) : null,
  titles: mockScene === "settings-accounts" ? 37 : 0,
  inLibrary: mockScene === "settings-accounts" ? 2 : 0,
};
let mockXboxCancelled = false;
/** The Epic account (commands/accounts.rs): signed in in the accounts scene. */
const mockEpic: EpicStatus = {
  account: mockScene === "settings-accounts" ? { displayName: "NimbusPlayer", accountId: "0123456789abcdef0123456789abcdef" } : null,
  fetchedAt: mockScene === "settings-accounts" ? ago(42) : null,
  games: mockScene === "settings-accounts" ? 12 : 0,
  inLibrary: mockScene === "settings-accounts" ? 1 : 0,
};
let mockEpicCancelled = false;
/** Games whose line has online auto-sync on (sync/auto.rs). */
const mockAuto = new Set<string>(["celeste"]);
/** Save folders picked in the preview (`change_save_folder`), by game. */
const mockPlaces: Record<string, string[]> = {};
// `?scene=game-detail-unplaced`: Celeste's newest save comes from a device that keeps it in a folder this one doesn't have (placement.rs).
let mockUnplaced: Unplaced | null =
  mockScene === "game-detail-unplaced" || mockScene === "handheld-unplaced" ? { folder: "drive-d/Games/Celeste/Saves", there: "D:\\Games\\Celeste\\Saves", device: "LAPTOP", files: 3 } : null;
/** The other devices that have a game, from their lists of games (presence.rs): a Steam Deck that added it, a handheld or laptop that only installed it. */
const mockGameDevices: Record<string, GameDevices["devices"]> = {
  celeste: [
    { device: "STEAM-DECK", kind: "deck", platform: "pc", added: true },
    { device: "GPD-Win-Mini", kind: "handheld", platform: "pc:epic", added: false },
  ],
  "hollow-knight": [
    { device: "STEAM-DECK", kind: "deck", platform: "pc:steam", added: true },
    { device: "GPD-Win-Mini", kind: "handheld", platform: "pc:steam", added: false },
  ],
  "dolphin-gale01": [
    { device: "STEAM-DECK", kind: "deck", platform: "emu:dolphin", added: true },
    { device: "LAPTOP", kind: "laptop", platform: "emu:dolphin", added: false },
  ],
};
const platformMarks: PlatformMarks = {
  "recomp:longshot": { label: "Longshot", logo: art(4079546474, "_icon.png") },
  "recomp:fefw": { label: "fefw recomp", logo: art(2661209017, "_icon.png") },
  "emu:shadps4": { label: "Lantern Engine", logo: art(4000695018, "_icon.png") },
  pc: { label: "PC", logo: null },
  "pc:xbox": { label: "Xbox", logo: null },
  "pc:steam": { label: "Steam", logo: null },
  "pc:epic": { label: "Epic Games", logo: null },
  "pc:gog": { label: "GOG", logo: null },
  switch: { label: "Switch", logo: "/app-icon-small.svg" },
  "emu:ryujinx": { label: "Ryujinx", logo: null },
  "emu:cemu": { label: "Cemu", logo: null },
  "emu:dolphin": { label: "Dolphin", logo: null },
};
for (const [k, list] of Object.entries(snapshots)) for (const s of list) s.platform ??= mockPlatforms[k] ?? "pc";
/** What the version on this PC is called. */
const hereNameOf = (key: string) => (key === "celeste" ? L("PC 版", "PC version") : (platformMarks[mockPlatforms[key] ?? "pc"]?.label ?? "PC"));

// The save this PC is at, where it isn't the newest one; the line each game follows here.
const syncedId: Record<string, string> = { "bloodborne-lantern": "01BB1", "slay-the-spire": "01STS2" };
const lineOf: Record<string, string> = {};
const undoTo: Record<string, string> = {};
let made = 0;
const headOf = (key: string) => historyOf(key).find((s) => s.trigger !== "pre-restore" && s.trigger !== "conflict-keep")?.id ?? null;
const kidLine = () => ({ id: "solo-9d2k", name: L("孩子的电脑", "Kid's PC") });
const kidSave = () => snap("01KID1", 60 * 20, "KID-PC", "auto-exit", 905000, 11, { platform: "recomp:longshot", head: true });
const newerDismissed = new Set<string>();

const mockDevices: DeviceInfo[] = [
  {
    id: "d-mock",
    name: "DESKTOP-MAIN",
    os: "windows x86_64",
    appVersion: "1.0.0",
    lastSeen: ago(1),
    layout: 2,
    kind: "desktop",
    installs: [
      { game: "zelda-oot-longshot", line: "main", dir: "zelda-oot-longshot", synced: "01OOT5", syncedAt: ago(35), platform: "recomp:longshot" },
      { game: "bloodborne-lantern", line: "main", dir: "bloodborne-lantern", synced: "01BB1", syncedAt: ago(60 * 48), platform: "emu:shadps4" },
      { game: "fe-fortunes-weave", line: "main", dir: "fe-fortunes-weave", synced: "01FE2", syncedAt: ago(60 * 3), platform: "recomp:fefw" },
      { game: "celeste", line: "main", dir: "celeste", synced: "01CE4", syncedAt: ago(50), platform: "pc" },
      { game: "slay-the-spire", line: "main", dir: "slay-the-spire", synced: "01STS2", syncedAt: ago(60 * 2), platform: "pc:steam" },
    ],
  },
  {
    id: "d-laptop",
    name: "LAPTOP",
    os: "windows x86_64",
    appVersion: "1.0.0",
    lastSeen: ago(20),
    layout: 2,
    kind: "laptop",
    installs: [
      { game: "celeste", line: "main", dir: "celeste", synced: "01CE3", syncedAt: ago(60 * 5), platform: "pc:xbox" },
      { game: "celeste-gog", line: "main", dir: "celeste-gog", synced: "01GOG3", syncedAt: ago(20), platform: "pc" },
      { game: "slay-the-spire", line: "main", dir: "slay-the-spire", synced: "01STS2", syncedAt: ago(60 * 2), platform: "pc:steam" },
    ],
  },
  {
    id: "d-handheld",
    name: "GPD-Win-Mini",
    os: "windows x86_64",
    appVersion: "0.6.2",
    lastSeen: ago(60 * 5),
    kind: "handheld",
    installs: [
      { game: "bloodborne-lantern", line: "main", dir: "bloodborne-lantern", synced: "01BB2", syncedAt: ago(60 * 5), platform: "emu:shadps4" },
      { game: "zelda-oot-longshot", line: "main", dir: "zelda-oot-longshot", synced: "01OOT4", syncedAt: ago(60 * 26), platform: "recomp:longshot" },
    ],
  },
  {
    id: "d-kid",
    name: "KID-PC",
    os: "windows x86_64",
    appVersion: "1.0.0",
    lastSeen: ago(60 * 7),
    layout: 2,
    kind: "desktop",
    installs: [
      { game: "zelda-oot-longshot", line: "solo-9d2k", dir: "zelda-oot-longshot", synced: "01KID1", syncedAt: ago(60 * 20), platform: "recomp:longshot" },
      { game: "celeste", line: "solo-9d2k", dir: "celeste", synced: "01CEK", syncedAt: ago(60 * 7), platform: "pc" },
    ],
  },
];

/** The other sources of a game's saves (`save_sources`): Celeste's GOG and Xbox versions and a device that keeps its own; Ocarina of Time's kid's PC and its N64 version. */
/** Breath of the Wild in Ryujinx (the sample beside its Cemu version and the Switch's own saves). */
const BOTW_NX = "ryujinx-01007ef00011e000";

function mockSources(key: string): SaveSource[] {
  // The Switch's own saves are Ryujinx's very files: taken as they are. Cemu's
  // (a Wii U save) can't be used here, so the Saves tab leaves it out.
  if (key === BOTW_NX)
    return [
      {
        id: "version:nx-01007ef00011e000",
        kind: "version",
        name: "Switch",
        platform: "switch",
        key: "nx-01007ef00011e000",
        devices: ["Switch"],
        snapshots: [snap("01NX1", 60 * 24 * 6, "Switch", "auto-exit", 2400000, 4, { platform: "switch", head: true, playtime: 41 * 3600 })],
        take: { kind: "copy" },
      },
      {
        id: "version:cemu-botw",
        kind: "version",
        name: "Cemu",
        platform: "emu:cemu",
        key: "cemu-botw",
        devices: ["DESKTOP-MAIN"],
        snapshots: [snap("01CM1", 60 * 30, "DESKTOP-MAIN", "auto-exit", 1800000, 3, { platform: "emu:cemu", head: true })],
        take: { kind: "never", reason: L("Cemu 和这个版本的存档格式不同，也没有规则说明它们能互相读取", "Cemu keeps its saves in another format than this version, and no rule says they can read each other's") },
      },
    ];
  const kid: SaveSource = {
    id: `line:${kidLine().id}`,
    kind: "device",
    name: kidLine().name,
    platform: mockPlatforms[key] ?? "pc",
    line: kidLine().id,
    devices: ["KID-PC"],
    snapshots: [{ ...kidSave(), platform: mockPlatforms[key] ?? "pc" }],
    take: { kind: "copy" },
  };
  if (key === "celeste")
    return [
      {
        id: "version:celeste-gog",
        kind: "version",
        name: L("GOG 版", "GOG version"),
        platform: "pc",
        key: "celeste-gog",
        devices: ["LAPTOP"],
        snapshots: [
          snap("01GOG3", 20, "LAPTOP", "auto-exit", 6480, 3, { platform: "pc", head: true, playtime: 13.5 * 3600, installedVersion: "1.4.0.0" }),
          snap("01GOG1", 60 * 50, "LAPTOP", "manual", 6020, 3, { platform: "pc", comment: L("第八章之前", "Before chapter 8"), locked: true, playtime: 11 * 3600 }),
        ],
        take: { kind: "convert", how: "files" },
      },
      {
        id: "version:celeste-xbox",
        kind: "version",
        name: L("Xbox 版", "Xbox version"),
        platform: "pc:xbox",
        key: "celeste-xbox",
        devices: ["ROG-ALLY"],
        snapshots: [snap("01XB2", 60 * 26 * 3, "ROG-ALLY", "auto-exit", 6150, 3, { platform: "pc:xbox", head: true, playtime: 8 * 3600 })],
        take: { kind: "convert", how: "xbox" },
      },
      { ...kid, name: "KID-PC", snapshots: [snap("01CEK", 60 * 7, "KID-PC", "auto-exit", 5980, 3, { platform: "pc", head: true })], platform: "pc" },
    ];
  if (key === "denshattack-xbox")
    return [
      {
        id: "version:denshattack",
        kind: "version",
        name: L("Steam 版", "Steam version"),
        platform: "pc:steam",
        key: "denshattack",
        devices: ["DESKTOP-MAIN"],
        snapshots: [snap("01DA2", 120, "DESKTOP-MAIN", "auto-exit", 3_558_537, 4, { platform: "pc:steam", head: true, playtime: 6.5 * 3600 })],
        take: { kind: "convert", how: "xbox" },
      },
    ];
  if (key === "zelda-oot-longshot")
    return [
      {
        id: "version:oot-n64",
        kind: "version",
        name: "RetroArch",
        platform: "pc",
        key: "oot-n64",
        devices: ["Steam Deck"],
        snapshots: [snap("01N64", 60 * 24 * 9, "Steam Deck", "auto-exit", 32768, 1, { platform: "pc", head: true })],
        take: { kind: "never", reason: L("RetroArch 和这个版本的存档格式不同，也没有规则说明它们能互相读取", "RetroArch keeps its saves in another format than this version, and no rule says they can read each other's") },
      },
      kid,
    ];
  return [];
}

/** The other devices with the same version of a game: in step, but for the kid's PC, which has its sync off. */
const mockSame: Record<string, SyncDevice[]> = {
  "zelda-oot-longshot": [
    { name: "Steam Deck", kind: "deck", on: true },
    { name: "KID-PC", kind: "desktop", on: false, line: kidLine().id },
  ],
  celeste: [{ name: "STEAM-DECK", kind: "deck", on: true }],
  hades: [{ name: "Steam Deck", kind: "deck", on: true }],
  "slay-the-spire": [{ name: "LAPTOP", kind: "laptop", on: true }],
};
/** Switches of the 「同步」 row turned in the preview: `<game>/<version>`. */
const turned = new Map<string, boolean>();
/** Games saves were converted into by hand in the preview: from then on a version in another format can be turned on. */
const byHand = new Set<string>();

/** The other versions of a game: in step, off, or never (versions.rs). */
function mockVersions(key: string): SyncVersion[] {
  const here = (k: string): SyncDevice[] => (overview.games.some((g) => g.key === k) ? [{ name: "DESKTOP-MAIN", kind: "desktop", on: true, key: k }] : []);
  const there = (name: string, kind: string): SyncDevice[] => [{ name, kind, on: true }];
  const all: Record<string, (Omit<SyncVersion, "converts"> & { converts?: boolean })[]> = {
    // Another store's versions: one turned on, one off, and the Xbox app's, which only its own page turns on.
    "mhgu-recomp": [{ id: "player", platform: "switch", on: false, devices: there("Switch", "switch") }],
    celeste: [
      { id: "pc:steam", platform: "pc:steam", on: true, devices: here("celeste-steam") },
      { id: "pc:gog", platform: "pc:gog", on: false, devices: there("LAPTOP", "laptop") },
      { id: "xbox", platform: "pc:xbox", on: false, devices: there("ROG-ALLY", "handheld"), block: "xbox" },
    ],
    "celeste-steam": [{ id: "pc", platform: "pc:epic", on: true, devices: here("celeste") }],
    "doom-eternal": [{ id: "pc:steam", platform: "pc:steam", on: false, devices: there("LAPTOP", "laptop") }],
    "slay-the-spire": [{ id: "pc:gog", platform: "pc:gog", on: false, devices: there("GPD-Win-Mini", "handheld"), block: "steamCloud" }],
    // The Switch's own saves are Ryujinx's very files: on by themselves. Cemu's are a Wii U's.
    [BOTW_NX]: [
      { id: "player", platform: "switch", name: L("小明", "Robin"), on: true, devices: there("Switch", "switch") },
      { id: "emu:cemu", platform: "emu:cemu", on: false, devices: here("cemu-botw"), block: "format" },
    ],
    "cemu-botw": [
      { id: "emu:ryujinx", platform: "emu:ryujinx", on: false, devices: here(BOTW_NX), block: "format" },
      { id: "player", platform: "switch", name: L("小明", "Robin"), on: false, devices: there("Switch", "switch"), block: "format" },
    ],
    // The same farm, kept in another way on a PC: converted, once by hand before that can be turned on.
    [STARDEW_NX]: [
      { id: "stardew/switch-robin", platform: "switch", name: L("小明", "Robin"), on: true, devices: there("Switch", "switch") },
      { id: "steam/stardew", platform: "pc:steam", on: false, converts: true, devices: there("LAPTOP", "laptop"), block: byHand.has(STARDEW_NX) ? undefined : "convert" },
    ],
    denshattack: [{ id: "xbox", platform: "pc:xbox", on: false, devices: here("denshattack-xbox"), block: "xbox" }],
    "denshattack-xbox": [{ id: "pc:steam", platform: "pc:steam", on: false, devices: here("denshattack") }],
  };
  return (all[key] ?? []).filter((v) => v.devices.length > 0).map((v) => ({ converts: false, ...v, on: turned.get(`${key}/${v.id}`) ?? v.on }));
}

/** The version of the 「同步」 row that another source of saves is. */
const versionOf: Record<string, string> = { "version:nx-01007ef00011e000": "player", "version:celeste-gog": "pc:gog", "version:denshattack": "pc:steam" };

/**
 * The other sources of a game's saves. A version it syncs with isn't one: what
 * that one saves is in this game's history (elsewhere.rs, {@link historyOf}).
 */
function otherSources(key: string): SaveSource[] {
  const on = new Set(mockVersions(key).filter((v) => v.on).map((v) => v.id));
  return (lineOf[key] ?? "main") === "main" ? mockSources(key).filter((s) => !on.has(versionOf[s.id])) : [];
}

/** The saves of the line a game is on: its own, and those of the versions it syncs with. */
function historyOf(key: string): SnapshotSummary[] {
  const own = snapshots[key] ?? [];
  const on = (lineOf[key] ?? "main") === "main" ? mockVersions(key).filter((v) => v.on) : [];
  const theirs = on.flatMap((v) => [
    ...v.devices.flatMap((d) => (d.key ? (snapshots[d.key] ?? []) : [])),
    ...mockSources(key).filter((s) => versionOf[s.id] === v.id).flatMap((s) => s.snapshots.map((x) => ({ ...x, head: undefined }))),
  ]);
  return theirs.length ? [...own, ...theirs].sort((a, b) => b.createdAt.localeCompare(a.createdAt)) : own;
}

/** Who a game syncs with (the 「同步」 row), by the line it follows here. */
function mockSync(key: string): SyncRow {
  const at = lineOf[key] ?? "main";
  const few = at !== "main" && at !== "own";
  return {
    with: few ? "few" : at === "main" ? "everyone" : "nobody",
    followed: false,
    devices: (mockSame[key] ?? []).map((d) => ({ ...d, on: few ? d.line === at : d.on })),
    versions: mockVersions(key).map((v) => ({ ...v, on: v.on && !few })).sort((a, b) => Number(b.on) - Number(a.on) || Number(!!a.block) - Number(!!b.block)),
  };
}

const trash: Record<string, TrashedSnapshot[]> = {
  "zelda-oot-longshot": [{ snapshot: snap("01OOT0", 60 * 24 * 6, "DESKTOP-MAIN", "auto-exit", 790000, 10), deletedAt: ago(60 * 24 * 2), deletedBy: "DESKTOP-MAIN" }],
};
if (!mockScene) {
  trash["slay-the-spire"] = [
    { snapshot: snap("01STS0", 60 * 24 * 20, "LAPTOP", "auto-exit", 45000, 6), deletedAt: ago(60 * 24 * 3), deletedBy: "LAPTOP", reason: "incomplete" },
  ];
}

function report(key: string, status: StatusReport["status"], files: number, size: number): StatusReport {
  const list = snapshots[key] ?? [];
  const head = list.find((s) => s.trigger !== "pre-restore" && s.trigger !== "conflict-keep") ?? null;
  // The saves here are the newest save when synced, the one before it when the cloud is newer, else saves of their own.
  const at = status === "synced" ? head : status === "cloudNewer" ? (list.find((s) => s.id !== head?.id && !s.side) ?? null) : null;
  return {
    status,
    message: null,
    localFiles: files,
    localSize: size,
    localHash: at?.contentHash ?? `local-${key}`,
    localAt: at?.createdAt ?? ago(40),
    head,
    snapshotCount: list.length,
    lastSyncedId: list[0]?.id ?? null,
    lastSyncAt: list[0]?.createdAt ?? null,
    pending: 0,
    checkedAt: new Date().toISOString(),
    ...(status === "conflict" ? { whoChanged: "both" as const } : {}),
  };
}

const checks: Record<string, StatusReport> = {
  "zelda-oot-longshot": report("zelda-oot-longshot", "synced", 14, 1258291),
  "fe-fortunes-weave": report("fe-fortunes-weave", "localChanged", 4, 56422),
  "bloodborne-lantern": report("bloodborne-lantern", "conflict", 16, 15309618),
  "ryujinx-0100e65002bb8000": { ...report("ryujinx-0100e65002bb8000", "cloudNewer", 4, 398000), tooNew: "1.6.15" },
};
if (!mockScene) checks["slay-the-spire"] = { ...report("slay-the-spire", "synced", 6, 48200), incomplete: true };
// What else a conflict can be: only the cloud's saves differ, none are here, the game was begun anew here once its
// saves were gone, nobody can tell who changed them, or that because an older Ludonimbus on the other device didn't say what
// its saves went on from.
const mockConflicts: Record<string, Partial<StatusReport>> = {
  apart: { whoChanged: "cloud" },
  none: { whoChanged: "cloud", localFiles: 0, localSize: 0, localHash: "empty", localAt: undefined },
  anew: { whoChanged: "anew" },
  unsure: { whoChanged: "unknown" },
  older: { whoChanged: "unknown", olderApp: "GPD-Win-Mini" },
};
const mockConflict = /^(?:game-detail|handheld)-conflict-(\w+)$/.exec(mockScene)?.[1];
if (mockConflict) Object.assign(checks["bloodborne-lantern"], mockConflicts[mockConflict]);
// One of the folders the game keeps its saves in is gone: the others are here.
if (mockScene === "game-detail-missing") checks["zelda-oot-longshot"] = { ...report("zelda-oot-longshot", "savesMissing", 11, 1048576), missing: ["E:\\Games\\Longshot\\save"] };

/** What a sample version's saves are (savelib.rs `format_of`), from its other fields. */
function mockFormat(g: Pick<GameView, "adapter" | "saves" | "installedBy" | "source"> & { store?: GameView["store"] }): SaveFormat {
  // Stardew Valley's saves go between its Switch and PC versions by its rule.
  const rule = g.saves.some((s) => s.includes("0100e65002bb8000")) ? "stardew-valley" : null;
  const consoles: Record<string, string> = { ryujinx: "switch", eden: "switch", dolphin: "gc-wii", cemu: "wiiu", pcsx2: "ps2", azahar: "3ds" };
  // The files themselves (savelib.rs `files_of`): the Switch emulators and the Switch share one name.
  const files = (reader: string) => (g.saves.length && !g.saves.includes("{ludusavi}") ? `${reader}\n${g.saves.join("\n")}` : null);
  if (g.source.kind === "emulator" && g.adapter) {
    const scope = consoles[g.adapter] ?? g.adapter;
    return { kind: `emu:${g.adapter}`, scope, rule, files: files(scope === "switch" ? "switch" : g.adapter) };
  }
  if (g.source.kind === "recomp" && g.adapter) return { kind: `recomp:${g.adapter}`, scope: g.adapter, rule, files: files(g.adapter) };
  if (g.source.kind === "console") return { kind: "switch", scope: "switch", rule, files: files("switch") };
  return { kind: g.store ? "steam" : (g.installedBy ?? "pc"), scope: "pc", rule, files: null };
}

function game(key: string, name: string, appid: number, platform: string, exe: string, saves: string[], extra: Partial<GameView> = {}): GameView {
  const g: GameView = {
    key,
    name,
    title: null,
    adapter: key,
    adapterName: name,
    platform,
    exe,
    exeExists: true,
    playable: true,
    install: exe.replace(/\\[^\\]+$/, ""),
    args: "",
    saves,
    // Worked out from the rest below, as overview.rs does.
    ownSaves: [],
    byLudusavi: false,
    exclude: [],
    waitFor: [],
    customSaves: false,
    // `{ludusavi}` here only marks a game Ludusavi finds the saves of.
    defaultSaves: saves.filter((s) => s !== "{ludusavi}"),
    defaultWaitFor: key === "zelda-oot-longshot" ? ["longshot.exe"] : [],
    uploadOnGameExit: key === "zelda-oot-longshot",
    hasGameProcess: key === "zelda-oot-longshot",
    ludusaviTitle: null,
    autoSync: true,
    // `?scene=steam-name-stale`: Steam's file still has the name from before a rename.
    steam: { account: "12345678", appid, enabled: true, created: false, name: mockScene === "steam-name-stale" ? `${name} (old)` : name, wanted: name },
    health: { state: "ok" },
    art: { cover: art(appid, "p.png"), wide: null, hero: art(appid, "_hero.png"), logo: art(appid, "_logo.png"), icon: art(appid, "_icon.png") },
    running: false,
    lastSyncAt: snapshots[key]?.[0]?.createdAt ?? null,
    lastSyncedDevice: snapshots[key]?.[0]?.deviceName ?? null,
    conflict: null,
    lastError: null,
    pending: 0,
    lastCheck: checks[key] ?? null,
    playtime: playtime[key] ?? { totalSecs: 0, lastPlayed: null, devices: [] },
    // A recomp's logo is its program's icon, which is the game's icon here.
    source: { kind: "recomp", name: null, detail: platform || null, label: null, logo: appid ? art(appid, "_icon.png") : null },
    family: key,
    link: null,
    joined: false,
    xboxContainers: false,
    replaced: null,
    store: null,
    // The platform that installed it (overview.rs `installed_by`): Steam's own games, and the Epic / Xbox samples below.
    installedBy: extra.store ? "steam" : null,
    // Worked out from the rest below.
    format: { kind: null, scope: "pc", rule: null, files: null },
    autoPull: !!appid,
    // Online auto-sync of its line (sync/auto.rs): on for Celeste, whose desktop and laptop share one line; Steam's own games can't (Steam Cloud).
    auto: { on: mockAuto.has(key), blocked: extra.store ? "steamCloud" : null },
    // Worked out over the library in `get_overview` (the backend: lastplayed.rs).
    lastPlayed: null,
    current: false,
    ...extra,
  };
  if (!extra.format) g.format = mockFormat(g);
  // The list the game keeps (spec::effective): its own replaces Ludusavi's unless {ludusavi} stays in it.
  if (g.customSaves && !extra.ownSaves) g.ownSaves = g.saves;
  if (extra.byLudusavi === undefined) g.byLudusavi = !!g.ludusaviTitle && !g.adapter && (!g.customSaves || g.ownSaves.includes("{ludusavi}"));
  return g;
}

/** A game only the cloud has (added on another device). */
function cloudGame(key: string, name: string, family: string, source: CloudOnlyView["source"], extra: Partial<CloudOnlyView> = {}): CloudOnlyView {
  const c: CloudOnlyView = {
    key,
    name,
    adapter: null,
    adapterName: null,
    platform: null,
    ludusaviTitle: name,
    saves: [],
    source,
    installedBy: null,
    // What its save lines say (savelib.rs `cloud_format`): worked out below.
    format: { kind: null, scope: "pc", rule: null, files: null },
    art: { cover: null, wide: null, hero: null, logo: null, icon: null },
    playtime: devicePlaytime(0, 6, 0),
    family,
    link: null,
    lastPlayed: null,
    current: false,
    devices: mockGameDevices[key] ?? [],
    ...extra,
  };
  if (!extra.format) c.format = mockFormat(c);
  return c;
}

/** An emulator game (no artwork in the preview: shows the name instead). */
/** A Switch emulator's Stardew Valley: the PC version keeps the same farm in another way, and a rule converts it. */
const STARDEW_NX = "ryujinx-0100e65002bb8000";

function emuGame(key: string, name: string, emulator: string, platform: string, exe: string, saves: string[], hours: number): GameView {
  return game(key, name, 0, platform, exe, saves, {
    adapter: emulator.toLowerCase(),
    adapterName: emulator,
    customSaves: true,
    steam: null,
    health: { state: "notLinked" },
    art: { cover: null, wide: null, hero: null, logo: null, icon: null },
    lastSyncAt: ago(60 * hours),
    lastSyncedDevice: "DESKTOP-MAIN",
    playtime: devicePlaytime(hours, 0, 0),
    // No emulator logos in the preview: they come from the emulators themselves.
    source: { kind: "emulator", name: emulator, detail: platform, label: null, logo: null },
  });
}

/** Hours Ludonimbus recorded on this PC and the laptop, and what Steam counted itself (the account's: on no device). */
function devicePlaytime(hours: number, laptopHours: number, steamHours: number): PlaytimeSummary {
  const devices: PlaytimeDevice[] = [];
  if (hours) devices.push({ device: "d-mock", deviceName: "DESKTOP-MAIN", secs: hours * 3600, lastPlayed: ago(26), thisDevice: true });
  if (laptopHours) devices.push({ device: "d-laptop", deviceName: "LAPTOP", secs: laptopHours * 3600, lastPlayed: ago(60 * 30), thisDevice: false });
  const sources = [
    { source: "steam", name: "Steam", secs: steamHours * 3600 },
    { source: "ludonimbus", name: "", secs: (hours + laptopHours) * 3600 },
  ].filter((s) => s.secs > 0);
  sources.sort((a, b) => b.secs - a.secs);
  return { totalSecs: (steamHours + hours + laptopHours) * 3600, lastPlayed: ago(26), devices, sources };
}

const playtime: Record<string, PlaytimeSummary> = {
  "zelda-oot-longshot": devicePlaytime(4.5, 4.2, 12),
  "fe-fortunes-weave": devicePlaytime(7.3, 0, 0),
  "bloodborne-lantern": devicePlaytime(11, 9.5, 20),
  // Played as two versions: Steam's own count, and what Ludonimbus recorded of the other.
  celeste: devicePlaytime(0, 3.5, 9),
};

const overview: Overview = {
  deviceId: "d-mock",
  deviceName: "DESKTOP-MAIN",
  deviceKind: "desktop",
  cloud: { id: "mock", kind: "googleDrive", label: "player@example.com", error: null },
  steamFound: true,
  // `?scene=steam-name-stale`: Steam closed, so its file says the name it has.
  steamRunning: mockScene !== "steam-name-stale",
  // Said with each answer (`mockCollections`).
  collections: { library: { name: "Ludonimbus", steam: true, hidden: false }, favorite: { name: "", steam: true, hidden: false }, list: [] },
  cloudFetchedAt: ago(2),
  paused: null,
  // Hollow Knight was added on the laptop only; so was Celeste's GOG version
  // (one game with this PC's Celeste in the save library).
  cloudOnly: [
    // Saved on the laptop's Steam: its Steam version installed here (`mockInstalls`) is the same version, nothing to convert.
    cloudGame("hollow-knight", "Hollow Knight", "hollow-knight", { kind: "pc", name: null, detail: null, label: "Steam", logo: null }, { installedBy: "steam" }),
    cloudGame("celeste-gog", "Celeste", "celeste", { kind: "pc", name: null, detail: null, label: "GOG", logo: null }, { format: { kind: "gog", scope: "pc", rule: null, files: null } }),
  ],
  // Games deleted from the library (「最近删除」, cloudtrash.rs): none until the mock deletes one.
  deleted: [],
  games: [
    game("zelda-oot-longshot", L("塞尔达传说：时之笛", "The Legend of Zelda: Ocarina of Time"), 4079546474, L("Longshot（原生重制）", "Longshot (native port)"), "C:\\Users\\me\\AppData\\Local\\Programs\\LongshotLauncher\\LongshotLauncher.exe", ["{data}/save/**"]),
    game("fe-fortunes-weave", L("火焰纹章：万缕千丝", "Fire Emblem: Fortune's Weave"), 2661209017, "fefw recomp", "C:\\Users\\me\\Desktop\\Switch\\fefw-recomp-0.2.7\\fefw.exe", ["{install}/save/**"], {
      art: { cover: art(2661209017, "p.jpg"), wide: null, hero: art(2661209017, "_hero.png"), logo: art(2661209017, "_logo.png"), icon: art(2661209017, "_icon.png") },
      health: { state: "changed", exe: "C:\\Users\\me\\Desktop\\Switch\\fefw-recomp-0.2.7\\fefw.exe", launchOptions: "" },
    }),
    game("bloodborne-lantern", "Bloodborne", 4000695018, L("Lantern Engine（shadPS4）", "Lantern Engine (shadPS4)"), "C:\\Users\\me\\Desktop\\Switch\\Bloodborne\\BloodbornePC\\Bloodborne.exe", ["{install}/user/savedata/1/CUSA00207/**"], {
      art: { cover: art(4000695018, "p.png"), wide: null, hero: art(4000695018, "_hero.jpg"), logo: art(4000695018, "_logo.png"), icon: art(4000695018, "_icon.png") },
      conflict: { cloudId: "01BB2", cloudDevice: "GPD-Win-Mini", cloudCreatedAt: ago(300), localHash: "y", detectedAt: ago(10), localIsCandidate: true, whoChanged: "both" },
    }),
    game("celeste", "Celeste", 0, "", "D:\\Games\\Celeste\\Celeste.exe", ["{data}/Saves/**"], {
      adapter: null,
      adapterName: null,
      platform: null,
      ludusaviTitle: "Celeste",
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind: "pc", name: null, detail: null, label: null, logo: null },
      installedBy: "epic",
    }),
    game("starfield", "Starfield", 0, "", "", ["{ludusavi}"], {
      adapter: null,
      adapterName: null,
      platform: null,
      exe: null,
      exeExists: false,
      playable: false,
      install: null,
      ludusaviTitle: "Starfield",
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind: "pc", name: null, detail: null, label: null, logo: null },
    }),
    game("doom-eternal", "DOOM Eternal", 0, "", "C:\\XboxGames\\Doom Eternal - PC\\Content\\launcher\\idTechLauncher.exe", ["{ludusavi}"], {
      adapter: null,
      adapterName: null,
      platform: null,
      install: null,
      ludusaviTitle: "DOOM Eternal",
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind: "xbox", name: null, detail: null, label: null, logo: null },
      installedBy: "xbox",
    }),
  ],
};

// Emulator games for the source groups; left out of the docs screenshots
// (?scene=…) except the one that shows the groups.
if (!mockScene || mockScene === "library-sources" || mockScene === "library-list") {
  const gcWii = L("GameCube / Wii 模拟器", "GameCube / Wii emulator");
  const dolphin = "D:\\Emulators\\Dolphin-x64\\Dolphin.exe";
  const ryujinx = "C:\\Users\\me\\Desktop\\Switch\\ryujinx\\Ryujinx.exe";
  overview.games.push(
    emuGame("dolphin-rmge01", L("超级马力欧银河", "Super Mario Galaxy"), "Dolphin", gcWii, dolphin, ["{emu}/Wii/title/0001000?/524d4745/data/**"], 12.5),
    emuGame("dolphin-gale01", "Super Smash Bros. Melee", "Dolphin", gcWii, dolphin, ["{emu}/GC/*/Card ?/01-GALE-*.gci"], 40),
    emuGame("dolphin-gzle01", L("塞尔达传说：风之杖", "The Legend of Zelda: The Wind Waker"), "Dolphin", gcWii, dolphin, ["{emu}/GC/*/Card ?/01-GZLE-*.gci"], 22),
    emuGame("ryujinx-0100770008dd8000", "MONSTER HUNTER GENERATIONS ULTIMATE", "Ryujinx", L("Switch 模拟器", "Switch emulator"), ryujinx, ["{nxsave-0100770008dd8000}/**"], 64),
    emuGame("ryujinx-01006a800016e000", L("超级马力欧 奥德赛", "Super Mario Odyssey"), "Ryujinx", L("Switch 模拟器", "Switch emulator"), ryujinx, ["{nxsave-01006a800016e000}/**"], 18),
    emuGame("ryujinx-0100e65002bb8000", L("星露谷物语", "Stardew Valley"), "Ryujinx", L("Switch 模拟器", "Switch emulator"), ryujinx, ["{nxsave-0100e65002bb8000}/**"], 9),
    // The disc image it was started with is gone: saves only.
    { ...emuGame("pcsx2-slus21115", L("大神", "Okami"), "PCSX2", L("PS2 模拟器", "PS2 emulator"), "D:\\Emulators\\PCSX2\\pcsx2-qt.exe", ["{memcards}/Mcd001.ps2"], 31), playable: false },
    emuGame("azahar-00040000001b5000", L("宝可梦 究极之日", "Pokémon Ultra Sun"), "Azahar", L("3DS 模拟器", "3DS emulator"), "D:\\Emulators\\Azahar\\azahar.exe", ["{user}/sdmc/Nintendo 3DS/*/*/title/00040000/001b5000/data/**"], 45),
    // Added by hand (no rule), put in a group named by the user.
    game("mgba-emerald", L("宝可梦 绿宝石", "Pokémon Emerald"), 0, "", "D:\\Emulators\\mGBA\\mGBA.exe", ["{install}/saves/emerald.sav"], {
      adapter: null,
      adapterName: null,
      platform: null,
      customSaves: true,
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind: "custom", name: null, detail: null, label: "mGBA", logo: null },
    }),
  );
}

// Games Steam itself installed (see `steamCloudApps`): one backed up beside
// Steam Cloud, one Ludonimbus syncs. In the docs screenshots only on the Steam game page.
if (!mockScene || mockScene === "game-steam-settings") {
  const steamGame = (key: string, name: string, exe: string) =>
    game(key, name, 0, "", exe, ["{ludusavi}"], {
      adapter: null,
      adapterName: null,
      platform: null,
      ludusaviTitle: name,
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind: "pc", name: null, detail: null, label: null, logo: null },
    });
  overview.games.push(
    steamGame("slay-the-spire", "Slay the Spire", "D:\\SteamLibrary\\steamapps\\common\\SlayTheSpire\\SlayTheSpire.exe"),
    steamGame("hades", "Hades", "D:\\SteamLibrary\\steamapps\\common\\Hades\\x64\\Hades.exe"),
  );
}

// The user's shelves (「收藏」, collections); in the docs screenshots only where they are the subject.
/** What is chosen for the user's collections, by name; `kept`: there with no game in it. */
const mockChosen: Record<string, { steam: boolean; hidden: boolean; kept: boolean }> = {};
const collectionsScene = ["library-collections", "settings-collections", "handheld-collections"].includes(mockScene);
if (!mockScene || collectionsScene) {
  const shelve = (key: string, tags: string[]) => {
    const v = [...overview.games, ...(overview.cloudOnly ?? [])].find((g) => g.key === key);
    if (v) v.shelves = tags;
  };
  const playing = `col:${L("正在玩", "Playing")}`;
  shelve("zelda-oot-longshot", ["favorite", playing]);
  shelve("hades", ["favorite"]);
  shelve("bloodborne-lantern", [playing, `col:${L("魂类", "Soulslikes")}`]);
  shelve("celeste", [`col:${L("手柄友好", "Great with a controller")}`]);
  mockChosen[L("想玩", "Backlog")] = { steam: false, hidden: false, kept: true };
  mockChosen[L("手柄友好", "Great with a controller")] = { steam: true, hidden: true, kept: false };
}

/** The collections as overview.rs says them. */
function mockCollections(): CollectionsView {
  const tags = [...overview.games, ...overview.cloudOnly].flatMap((v) => v.shelves ?? []).filter((x) => x.startsWith("col:"));
  const kept = Object.entries(mockChosen).flatMap(([name, c]) => (c.kept ? [name] : []));
  const names = new Set([...tags.map((x) => x.slice(4)), ...kept]);
  return {
    ...overview.collections,
    list: [...names].sort().map((name) => ({ name, steam: mockChosen[name]?.steam ?? true, hidden: mockChosen[name]?.hidden ?? false })),
  };
}

/** A collection gone from every card (`to` null), or called otherwise. */
function mockRetag(from: string, to: string | null) {
  for (const v of [...overview.games, ...overview.cloudOnly]) {
    if (!v.shelves?.includes(`col:${from}`)) continue;
    const now = v.shelves.filter((x) => x !== `col:${from}`);
    v.shelves = to ? [...now, `col:${to}`] : now;
  }
  if (to && mockChosen[from]) mockChosen[to] = mockChosen[from];
  delete mockChosen[from];
}

// A Wii U game in Cemu, linked by hand to the Switch's own saves of it, and
// its Switch version in Ryujinx: a Switch save isn't a Wii U save, and
// Ryujinx's are the very files the Switch keeps, so 「存档转换」 doesn't list
// the game (Ryujinx's Saves tab takes the Switch's save as it is);
// 「自选两个版本」 still takes any two. Not in the docs screenshots.
if (!mockScene) {
  const botw = "cemu-botw";
  const name = L("塞尔达传说 旷野之息", "The Legend of Zelda: Breath of the Wild");
  snapshots["nx-01007ef00011e000"] = [snap("01NX1", 60 * 24 * 6, "Switch", "auto-exit", 2400000, 4)];
  snapshots[BOTW_NX] = [snap("01RJ1", 60 * 20, "DESKTOP-MAIN", "auto-exit", 2300000, 4, { platform: "emu:ryujinx" })];
  overview.games.push({
    ...emuGame(botw, name, "Cemu", L("Wii U 模拟器", "Wii U emulator"), "D:\\Emulators\\Cemu\\Cemu.exe", ["{mlc}/usr/save/00050000/101c9300/**"], 30),
    family: botw,
    link: `link:${botw}`,
  });
  overview.games.push({
    ...emuGame(BOTW_NX, name, "Ryujinx", L("Switch 模拟器", "Switch emulator"), "C:\\Users\\me\\Desktop\\Switch\\ryujinx\\Ryujinx.exe", ["{nxsave-01007ef00011e000}/**", "{nxdevice-01007ef00011e000}/**"], 12),
    family: botw,
  });
  overview.cloudOnly.push(
    cloudGame("nx-01007ef00011e000", name, botw, { kind: "console", name: "Switch", detail: null, label: null, logo: "/app-icon-small.svg" }, { saves: ["{nxsave-01007ef00011e000}/**", "{nxdevice-01007ef00011e000}/**"], link: `link:${botw}` }),
  );
}

// Celeste's Steam version on this PC too, on one card with the Epic one: its
// saves changed here and on the laptop. The card says so although the Epic
// version it shows is in sync (the library and its 「待处理」 filter).
if (!mockScene || mockScene.startsWith("library")) {
  snapshots["celeste-steam"] = [snap("01CS2", 60 * 3, "LAPTOP", "auto-exit", 6400, 3, { platform: "pc:steam" })];
  checks.celeste = report("celeste", "synced", 3, 6210);
  checks["celeste-steam"] = report("celeste-steam", "conflict", 3, 6380);
  overview.games.push(
    game("celeste-steam", "Celeste", 0, "", "D:\\SteamLibrary\\steamapps\\common\\Celeste\\Celeste.exe", ["{ludusavi}"], {
      adapter: null,
      adapterName: null,
      platform: null,
      ludusaviTitle: "Celeste",
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind: "pc", name: null, detail: null, label: "Steam", logo: null },
      family: "celeste",
      autoPull: false,
    }),
  );
}

// The save migration scenes: an Unreal game's Steam and Xbox app versions on
// this PC, one card. The Steam version has newer progress; its files are named
// otherwise than the Xbox version's containers (matched by save class).
const migrateScene = mockScene.startsWith("migrate");
if (migrateScene) {
  mockPlatforms.denshattack = "pc:steam";
  mockPlatforms["denshattack-xbox"] = "pc:xbox";
  snapshots.denshattack = [snap("01DA2", 120, "DESKTOP-MAIN", "auto-exit", 3_558_537, 4, { platform: "pc:steam", playtime: 6.5 * 3600 })];
  snapshots["denshattack-xbox"] = [snap("01DX1", 60 * 24 * 3, "DESKTOP-MAIN", "auto-exit", 3_302_110, 3, { platform: "pc:xbox", playtime: 4 * 3600 })];
  checks["denshattack-xbox"] = report("denshattack-xbox", "synced", 3, 3_302_110);
  const unreal = (key: string, label: string, kind: "pc" | "xbox", exe: string): GameView =>
    game(key, "Denshattack!", 0, "", exe, ["{ludusavi}"], {
      adapter: null,
      adapterName: null,
      platform: null,
      ludusaviTitle: "Denshattack!",
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind, name: null, detail: null, label, logo: null },
      family: "denshattack",
      xboxContainers: kind === "xbox",
    });
  overview.games.push(
    unreal("denshattack", "Steam", "pc", "D:\\SteamLibrary\\steamapps\\common\\Denshattack\\Denshattack.exe"),
    unreal("denshattack-xbox", "Xbox", "xbox", "C:\\XboxGames\\Denshattack\\Content\\Denshattack.exe"),
  );
}
/** The Xbox app runs at first in `?scene=migrate-xbox`: the screen sees it close after a few checks. */
let xboxAppChecks = 0;

/** The migration screen's plan: Celeste's saves by name; the Unreal game's into Xbox containers by save class. */
/** A conversion into a version installed here that isn't in the library (Stardew Valley's Switch saves into its Steam version, in the preview). */
function mockOutsidePlan(req: MigrationRequest): TransferPlan {
  const plan = mockMigration({ ...req, target: "" });
  const inst = mockInstalls(null).find((i) => i.id === req.targetInstall);
  const dir = "C:\\Users\\me\\AppData\\Roaming\\StardewValley\\Saves";
  return {
    ...plan,
    target: { name: L(`${inst?.storeName ?? "Steam"} 版`, `${inst?.storeName ?? "Steam"} version`), device: "DESKTOP-MAIN", at: ago(60 * 24 * 9), size: 3.9e5, files: 2, local: true },
    items: [
      { from: "Farm_1/Farm_1", to: `${dir}\\Farm_1\\Farm_1`, slot: null, size: 3.7e5, replaces: true, by: "rule", class: null },
      { from: "Farm_1/SaveGameInfo", to: `${dir}\\Farm_1\\SaveGameInfo`, slot: null, size: 2.1e4, replaces: true, by: "rule", class: null },
    ],
    open: [],
    left: [],
    slots: [],
    blockers: [],
    keep: "here",
    base: dir,
    matched: 2,
    formatRule: L("星露谷物语", "Stardew Valley"),
    crossPlatform: true,
    steamCloud: true,
  };
}

function mockMigration(req: MigrationRequest): TransferPlan {
  const target = overview.games.find((g) => g.key === req.target);
  const picks = new Map(req.picks.map((p) => [p.from, p.to]));
  const snapOf = (key: string, id: string | null) => [...(snapshots[key] ?? []), ...Object.values(snapshots).flat(), ...mockSources(req.target).flatMap((s) => s.snapshots)].find((s) => s.id === id);
  const src = snapOf(req.from.key, req.from.snapshot);
  const name = (key: string) => {
    const g = [...overview.games, ...overview.cloudOnly].find((x) => x.key === key);
    if (!g) return mockPlayers().find((p) => p.key === key)?.player ?? mockSources(req.target).find((s) => s.key === key)?.name ?? L("PC 版", "PC version");
    if (g.source.kind === "emulator" && g.source.name) return g.source.name;
    const label = g.source.label ?? (g.source.kind === "xbox" ? "Xbox" : null);
    return label ? L(`${label} 版`, `${label} version`) : L("PC 版", "PC version");
  };
  const inst = req.from.install ? mockInstalls(null).find((i) => i.id === req.from.install) : undefined;
  const plan: TransferPlan = {
    source: { name: inst ? L(`${inst.storeName} 版`, `${inst.storeName} version`) : name(req.from.key), device: src?.deviceName ?? "DESKTOP-MAIN", at: src?.createdAt ?? ago(5), size: src?.totalSize ?? 6400, files: src?.fileCount ?? 3, local: !req.from.snapshot },
    target: { name: name(req.target), device: "DESKTOP-MAIN", at: ago(60 * 24 * 3), size: 6210, files: 3, local: true },
    same: false,
    fromXbox: false,
    toXbox: false,
    xboxRule: null,
    items: [],
    open: [],
    left: [],
    slots: [],
    blockers: [],
    keep: "cloud",
    base: null,
    matched: 0,
    needsFolder: false,
    crossPlatform: false,
    formatRule: null,
    sourceVersion: null,
    targetVersion: null,
    tooNew: false,
    cloudTarget: false,
    steamCloud: false,
    newSlots: [],
    conversion: null,
    unconvertible: null,
    needsSave: false,
  };
  const place = (from: string, size: number, slot: string | null, by: TransferItem["by"], cls: string | null, choices: string[]) => {
    const picked = picks.get(from);
    const to = picked === undefined ? slot : picked;
    if (picked === null) return plan.left.push({ file: from, why: "skipped" });
    if (!to) return choices.length ? plan.open.push({ from, size, class: cls, choices }) : plan.left.push({ file: from, why: "noSlot" });
    const s = plan.slots.find((x) => x.id === to);
    plan.items.push({ from, to: s?.name ?? to, slot: to, size, replaces: true, by: picked === undefined ? by : "picked", class: picked === undefined && by === "class" ? cls : null });
  };
  if (target?.source.kind === "xbox") {
    const two = mockScene === "migrate-pick";
    const main = "Densha_SaveGame_C";
    plan.toXbox = true;
    plan.base = "C:\\Users\\me\\AppData\\Local\\Packages\\Example.Denshattack_x1y2z3\\SystemAppData\\wgs\\000901F2A1B2C3D4_000000000000000000000000646E3F8B";
    plan.slots = [
      { id: "DA_MS7 / Data", name: "DA_MS7", class: main, size: 104_212 },
      ...(two ? [{ id: "DA_MS8 / Data", name: "DA_MS8", class: main, size: 98_004 }] : []),
      { id: "DA_Screenshots / Data", name: "DA_Screenshots", class: "Densha_SaveScreenshots_C", size: 3_195_300 },
      { id: "DA_Settings_PD_1 / Data", name: "DA_Settings_PD_1", class: "Densha_SaveSettings_C", size: 2_594 },
    ];
    plan.target.files = plan.slots.length;
    plan.target.size = plan.slots.reduce((n, s) => n + s.size, 0);
    place("DA_Main_RELEASE.sav", 107_886, two ? null : "DA_MS7 / Data", "class", main, two ? ["DA_MS7 / Data", "DA_MS8 / Data"] : []);
    place("DA_Screenshots.sav", 3_448_000, "DA_Screenshots / Data", "name", null, []);
    place("DA_Settings_RELEASE.sav", 2_651, "DA_Settings_PD_1 / Data", "class", "Densha_SaveSettings_C", []);
    // A save the Xbox version has no slot for yet (a second profile): a new slot, only when asked (transfer.rs new_slots).
    if (req.newSlots) plan.items.push({ from: "DA_Profile2.sav", to: "DA_Profile2", slot: null, size: 1_200, replaces: false, by: "new", class: null });
    else {
      plan.newSlots.push("DA_Profile2.sav");
      plan.left.push({ file: "DA_Profile2.sav", why: "noSlot" });
    }
    plan.left.push({ file: "steam_autocloud.vdf", why: "storeFile" });
    if (mockScene === "migrate-xbox" && xboxAppChecks < 3) plan.blockers.push({ kind: "xboxApp", process: "XboxPcApp.exe" });
  } else if (req.target === "denshattack") {
    // Out of the Xbox containers onto the Steam version's files of the same save class.
    const dir = "C:\\Users\\me\\AppData\\Local\\Denshattack_Proto\\Saved\\SaveGames\\76561190000000000";
    plan.fromXbox = true;
    plan.base = dir;
    const files: [string, number, string][] = [
      ["DA_Main_RELEASE.sav", 107_886, "Densha_SaveGame_C"],
      ["DA_Screenshots.sav", 3_448_000, "Densha_SaveScreenshots_C"],
      ["DA_Settings_RELEASE.sav", 2_651, "Densha_SaveSettings_C"],
    ];
    plan.slots = files.map(([f, size, cls]) => ({ id: `${dir}\\${f}`, name: `${dir}\\${f}`, class: cls, size }));
    place("DA_MS7", 104_212, `${dir}\\DA_Main_RELEASE.sav`, "class", "Densha_SaveGame_C", []);
    place("DA_Screenshots.sav", 3_195_300, `${dir}\\DA_Screenshots.sav`, "name", null, []);
    place("DA_Settings_PD_1", 2_594, `${dir}\\DA_Settings_RELEASE.sav`, "class", "Densha_SaveSettings_C", []);
  } else if (req.target === STARDEW_NX) {
    // A farm from a PC, compressed for the Switch's version; the PC's copies of the save before stay behind.
    const dir = "C:\\Users\\me\\AppData\\Roaming\\Ryujinx\\bis\\user\\save\\0000000000000003\\0";
    plan.base = (req.base as string | null) ?? dir;
    plan.formatRule = L("星露谷物语", "Stardew Valley");
    plan.conversion = { from: "PC", to: "Switch", dropped: [] };
    [plan.sourceVersion, plan.targetVersion] = ["1.6.15", "1.6.15"];
    for (const [f, size] of [["Robin_318874402/Robin_318874402", 1_204_000], ["Robin_318874402/SaveGameInfo", 48_200]] as const) plan.items.push({ from: f, to: `${plan.base}\\${f.replace("/", "\\")}`, slot: null, size, replaces: true, by: "rule", class: null });
    for (const f of ["Robin_318874402/Robin_318874402_old", "Robin_318874402/SaveGameInfo_old"]) plan.left.push({ file: f, why: "notSave" });
  } else {
    const base = "C:\\Users\\me\\AppData\\Local\\Celeste\\Saves";
    plan.base = (req.base as string | null) ?? base;
    plan.slots = ["0.celeste", "settings.celeste"].map((f) => ({ id: `${base}\\${f}`, name: `${base}\\${f}`, class: null, size: 2048 }));
    for (const [i, f] of ["0.celeste", "1.celeste", "settings.celeste"].entries()) {
      const id = `${base}\\${f}`;
      if (i === 1) plan.items.push({ from: f, to: id, slot: null, size: 4096, replaces: false, by: "new", class: null });
      else place(f, 2048 * (i + 1), id, "name", null, []);
    }
  }
  plan.matched = plan.items.filter((i) => i.replaces).length;
  if (plan.open.length) plan.blockers.push({ kind: "pick", count: plan.open.length });
  return plan;
}

// Denshattack!: its Xbox version was added first and its Steam version later, and the
// Steam one is what was played last (Steam's own record): the card shows the Steam
// version, its page opens on it, and both are equal marks with Steam lit. ELDEN RING
// was backed up, then set to 「不备份」: its history stays in the cloud, its last check
// still says synced, and the library says 「不备份」.
if (libraryExtras) {
  const pcGame = (key: string, name: string, exe: string, extra: Partial<GameView>) =>
    game(key, name, 0, "", exe, ["{ludusavi}"], {
      adapter: null,
      adapterName: null,
      platform: null,
      ludusaviTitle: name,
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind: "pc", name: null, detail: null, label: null, logo: null },
      ...extra,
    });
  snapshots.denshattack = [
    snap("01DENX2", 60 * 24 * 3, "DESKTOP-MAIN", "auto-exit", 184000, 2, { platform: "pc:xbox" }),
    snap("01DENX1", 60 * 24 * 9, "DESKTOP-MAIN", "auto-exit", 171000, 2, { platform: "pc:xbox" }),
  ];
  snapshots["denshattack-2"] = [snap("01DENS1", 95, "DESKTOP-MAIN", "auto-exit", 186000, 2, { platform: "pc:steam" })];
  checks.denshattack = report("denshattack", "synced", 2, 184000);
  checks["denshattack-2"] = report("denshattack-2", "synced", 2, 186000);
  snapshots["elden-ring"] = [
    snap("01ER3", 60 * 24 * 2, "DESKTOP-MAIN", "auto-exit", 2.61e6, 9, { platform: "pc:steam" }),
    snap("01ER2", 60 * 24 * 5, "DESKTOP-MAIN", "auto-exit", 2.58e6, 9, { platform: "pc:steam" }),
    snap("01ER1", 60 * 24 * 12, "LAPTOP", "auto-exit", 2.4e6, 9, { platform: "pc:steam" }),
  ];
  checks["elden-ring"] = report("elden-ring", "synced", 9, 2.61e6);
  overview.games.push(
    pcGame("denshattack", "Denshattack!", "C:\\XboxGames\\Denshattack\\Content\\Denshattack.exe", {
      source: { kind: "xbox", name: null, detail: null, label: null, logo: null },
      family: "denshattack",
      lastPlayed: { at: ago(60 * 24 * 3), by: "saves" },
      playtime: devicePlaytime(6, 0, 0),
    }),
    pcGame("denshattack-2", "Denshattack!", "D:\\SteamLibrary\\steamapps\\common\\Denshattack\\Denshattack.exe", {
      family: "denshattack",
      lastPlayed: { at: ago(95), by: "steam" },
      playtime: devicePlaytime(3.5, 0, 0),
    }),
    pcGame("elden-ring", "ELDEN RING", "D:\\SteamLibrary\\steamapps\\common\\ELDEN RING\\Game\\eldenring.exe", {
      autoSync: false,
      lastPlayed: { at: ago(60 * 5), by: "steam" },
      playtime: devicePlaytime(84, 12, 0),
    }),
  );
}

/**
 * Each version's last play where the sample doesn't say (its last sync, else its
 * saves), and each game's current version: of those this PC can start (else with
 * saves here, else only in the cloud), the one played last (lastplayed.rs).
 */
function markCurrent(o: Overview) {
  for (const g of o.games) g.lastPlayed ??= g.lastSyncAt ? { at: g.lastSyncAt, by: "session" } : g.lastCheck?.localAt ? { at: g.lastCheck.localAt, by: "saves" } : null;
  const best = new Map<string, { rank: number; at: number; v: GameView | CloudOnlyView }>();
  const consider = (v: GameView | CloudOnlyView, rank: number) => {
    v.current = false;
    const at = v.lastPlayed ? Date.parse(v.lastPlayed.at) : 0;
    const b = best.get(v.family);
    if (!b || rank < b.rank || (rank === b.rank && at > b.at)) best.set(v.family, { rank, at, v });
  };
  for (const g of o.games) consider(g, g.playable ? 0 : 1);
  for (const c of o.cloudOnly) consider(c, 2);
  for (const b of best.values()) b.v.current = true;
}

/** The first-run guide: the games it added, and what the cloud has on a second device. */
const guideGames: GameView[] = [];
const emuSource = (name: string, detail: string): CloudOnlyView["source"] => ({ kind: "emulator", name, detail, label: null, logo: null });
const guideCloud: CloudOnlyView[] = [
  cloudGame("bloodborne-lantern", "Bloodborne", "bloodborne-lantern", { kind: "recomp", name: null, detail: "Lantern Engine", label: null, logo: null }, {
    adapter: "bloodborne-lantern",
    ludusaviTitle: null,
    art: { cover: art(4000695018, "p.png"), wide: null, hero: null, logo: null, icon: art(4000695018, "_icon.png") },
  }),
  cloudGame("celeste", "Celeste", "celeste", { kind: "pc", name: null, detail: null, label: null, logo: null }),
  cloudGame("hollow-knight", "Hollow Knight", "hollow-knight", { kind: "pc", name: null, detail: null, label: null, logo: null }),
  cloudGame("dolphin-gale01", "Super Smash Bros. Melee", "dolphin-gale01", emuSource("Dolphin", "GameCube / Wii"), {
    adapter: "dolphin",
    ludusaviTitle: null,
    saves: ["{emu}/GC/*/Card ?/01-GALE-*.gci"],
  }),
  cloudGame("pcsx2-slus21115", L("大神", "Okami"), "pcsx2-slus21115", emuSource("PCSX2", "PS2"), { adapter: "pcsx2", ludusaviTitle: null, saves: ["{memcards}/Mcd001.ps2"] }),
];

/** A game the guide added: shown in the library behind it, checked as a fresh PC would be. */
function guideAdd(key: string, name: string, files: number, size: number): string {
  if (guideGames.some((g) => g.key === key)) return key;
  if (secondDeviceScene) {
    // The cloud's saves came from the laptop; this PC has none yet, except Celeste, played here too.
    snapshots[key] = [snap(`01${key.slice(0, 4).toUpperCase()}`, 60 * 20, "LAPTOP", "auto-exit", size || 2.1e6, files || 4)];
    checks[key] = report(key, key === "celeste" ? "conflict" : key === "hollow-knight" ? "cloudNewer" : "canRestore", key === "celeste" ? 3 : 0, key === "celeste" ? 6000 : 0);
  } else {
    checks[key] = report(key, "notUploaded", files || 3, size || 12000);
  }
  guideGames.push(
    game(key, name, 0, "", `D:\\Games\\${name}\\${name}.exe`, ["{ludusavi}"], {
      adapter: null,
      adapterName: null,
      platform: null,
      ludusaviTitle: name,
      steam: null,
      health: { state: "notLinked" },
      art: { cover: null, wide: null, hero: null, logo: null, icon: null },
      source: { kind: "pc", name: null, detail: null, label: null, logo: null },
      family: key,
      autoPull: false,
      lastSyncAt: null,
      lastSyncedDevice: null,
    }),
  );
  return key;
}

function found(id: string, name: string, source: Found["source"], extra: Partial<Found> = {}): Found {
  return {
    id,
    name,
    source,
    exe: null,
    install: null,
    args: "",
    steamAccount: null,
    steamAppid: null,
    adapter: null,
    adapterName: null,
    saves: [],
    ludusaviTitle: null,
    saveFiles: 0,
    saveBytes: 0,
    saveSample: [],
    steamCloud: false,
    storeGame: false,
    storeAppid: null,
    addedKey: null,
    registryOnly: false,
    installStore: null,
    notInstalled: false,
    wholeEmulator: false,
    matchKey: name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, ""),
    ...extra,
  };
}

const quickScan: Found[] = [
  found("steam:12345678:4079546474", L("塞尔达传说：时之笛", "The Legend of Zelda: Ocarina of Time"), "steam", { exe: overview.games[0].exe, adapter: "zelda-oot-longshot", adapterName: "Longshot", addedKey: "zelda-oot-longshot", steamAccount: "12345678", steamAppid: 4079546474 }),
  found("steam:12345678:4000695018", "Bloodborne", "steam", { exe: overview.games[2].exe, adapter: "bloodborne-lantern", adapterName: "Lantern Engine", addedKey: "bloodborne-lantern", steamAccount: "12345678", steamAppid: 4000695018 }),
  found("steam:12345678:3112233445", "Ryujinx", "steam", { exe: "C:\\Users\\me\\Desktop\\Switch\\ryujinx\\Ryujinx.exe", adapter: "ryujinx", adapterName: L("Ryujinx（整个模拟器的存档）", "Ryujinx (whole emulator)"), wholeEmulator: true, steamAccount: "12345678", steamAppid: 3112233445 }),
  found("steam:12345678:3220011223", L("超级马力欧银河", "Super Mario Galaxy"), "steam", { exe: "D:\\Emulators\\Dolphin-x64\\Dolphin.exe", args: '-b -e "D:\\ROMs\\Wii\\Super Mario Galaxy.rvz"', adapter: "dolphin", adapterName: L("Dolphin（RMGE01）", "Dolphin (RMGE01)"), saves: ["{emu}/Wii/title/0001000?/524d4745/data/**"], steamAccount: "12345678", steamAppid: 3220011223 }),
  found("emulator:ryujinx:default:0100770008DD8000", "MONSTER HUNTER GENERATIONS ULTIMATE", "emulator", { exe: "C:\\Users\\me\\Desktop\\Switch\\ryujinx\\Ryujinx.exe", args: '"C:\\Users\\me\\Desktop\\Switch\\Games\\ROMS\\MONSTER HUNTER GENERATIONS ULTIMATE [0100770008dd8000][v0].nsp"', adapter: "ryujinx", adapterName: L("Ryujinx（0100770008DD8000）", "Ryujinx (0100770008DD8000)"), saves: ["{nxsave-0100770008dd8000}/**", "{nxdevice-0100770008dd8000}/**"], saveFiles: 4, saveBytes: 6.2e6, saveSample: ["C:\\Users\\me\\AppData\\Roaming\\Ryujinx\\bis\\user\\save\\0000000000000003\\0\\system"] }),
  found("emulator:dolphin:gc:GALE01", "Super Smash Bros. Melee", "emulator", { adapter: "dolphin", adapterName: L("Dolphin（GALE01）", "Dolphin (GALE01)"), saves: ["{emu}/GC/*/Card ?/01-GALE-*.gci"], saveFiles: 1, saveBytes: 4.0e4, saveSample: ["C:\\Users\\me\\Documents\\Dolphin Emulator\\GC\\USA\\Card A\\01-GALE-SuperSmashBros0110290334.gci"] }),
  found("recomplauncher:zelda64recomp", "The Legend of Zelda: Majora's Mask", "recomplauncher", { exe: "D:\\RecompLauncher\\Library\\zelda64recomp\\Zelda64Recompiled.exe", install: "D:\\RecompLauncher\\Library\\zelda64recomp", adapter: "zelda64recomp", adapterName: "The Legend of Zelda: Majora's Mask" }),
  found("steam:87654321:3998877665", "Star Rail Launcher", "steam", { exe: "D:\\Games\\StarRail\\launcher.exe", steamAccount: "87654321", steamAppid: 3998877665 }),
  // Installed per user by the newer Epic Games Launcher, on another drive; Epic says where it syncs the saves.
  found("epic:dc9d2e595d0e4650b35d659f90d41059", "Alan Wake 2", "epic", { exe: "D:\\EpicGames\\AlanWake2\\AlanWake2.exe", install: "D:\\EpicGames\\AlanWake2", ludusaviTitle: "Alan Wake II", platform: "epic", platformId: "dc9d2e595d0e4650b35d659f90d41059", saveFiles: 6, saveBytes: 1.6e6, saveSample: ["C:\\Users\\me\\AppData\\Local\\Remedy\\AlanWake2\\8f1c\\savegame-slot-01"] }),
  found("epic:Salt", "Celeste", "epic", { exe: "D:\\Games\\Celeste\\Celeste.exe", install: "D:\\Games\\Celeste", ludusaviTitle: "Celeste", addedKey: "celeste", platform: "epic", platformId: "Salt" }),
  found("xbox:Doom Eternal - PC", "Doom Eternal", "xbox", { exe: "C:\\XboxGames\\Doom Eternal - PC\\Content\\gamelaunchhelper.exe", install: "C:\\XboxGames\\Doom Eternal - PC\\Content", ludusaviTitle: "DOOM Eternal", installStore: "xbox", platform: "xbox", platformId: "Doom Eternal - PC" }),
  found("xbox:Denshattack!", "Denshattack!", "xbox", { exe: "C:\\XboxGames\\Denshattack!\\Content\\gamelaunchhelper.exe", install: "C:\\XboxGames\\Denshattack!\\Content", installStore: "xbox", platform: "xbox", platformId: "Denshattack!", saves: ["{localappdata}/Packages/Denshattack_8wekyb3d8bbwe/SystemAppData/wgs/**"], saveFiles: 3, saveBytes: 3.4e6 }),
  found("gog:1207658930", "The Witcher 3: Wild Hunt", "gog", { exe: "D:\\GOG Games\\The Witcher 3\\bin\\x64\\witcher3.exe", install: "D:\\GOG Games\\The Witcher 3", ludusaviTitle: "The Witcher 3: Wild Hunt", platform: "gog", platformId: "1207658930" }),
  // A game the cloud has (played on the laptop) that is installed here too: the library offers to import it.
  found("gog:1308320804", "Hollow Knight", "gog", { exe: "D:\\GOG Games\\Hollow Knight\\hollow_knight.exe", install: "D:\\GOG Games\\Hollow Knight", ludusaviTitle: "Hollow Knight", platform: "gog", platformId: "1308320804" }),
  found("ea:Titanfall2", "Titanfall 2", "ea", { exe: "C:\\Program Files\\EA Games\\Titanfall2\\Titanfall2.exe", install: "C:\\Program Files\\EA Games\\Titanfall2", ludusaviTitle: "Titanfall 2", installStore: "ea", platform: "ea", platformId: "Titanfall2" }),
  found("ubisoft:3539", L("刺客信条：起源", "Assassin's Creed Origins"), "ubisoft", { exe: "D:\\Ubisoft\\Assassin's Creed Origins\\ACOrigins.exe", install: "D:\\Ubisoft\\Assassin's Creed Origins", installStore: "ubisoft", platform: "ubisoft", platformId: "3539", launchUri: "uplay://launch/3539/0" }),
];

// A library to restore (scenes `library-import`, `library-importing`): the cloud's games installed here, of every kind.
if (mockScene === "library-import" || mockScene === "library-importing") {
  const add = (key: string, name: string, source: Partial<CloudOnlyView["source"]>, extra: Partial<CloudOnlyView>, f: Partial<Found>) => {
    overview.cloudOnly.push(cloudGame(key, name, key, { kind: "pc", name: null, detail: null, label: null, logo: null, ...source }, extra));
    quickScan.push(found(`folder:${key}`, name, "folder", f));
  };
  add("zelda-mm", "The Legend of Zelda: Majora's Mask", { kind: "recomp" }, { adapter: "zelda64recomp", platform: L("Zelda 64: Recompiled（N64）", "Zelda 64: Recompiled (N64)"), ludusaviTitle: null }, { exe: "D:\\Recomp\\Zelda64Recompiled.exe", adapter: "zelda64recomp" });
  add("mhgu", "MONSTER HUNTER GENERATIONS ULTIMATE", { kind: "emulator", name: "Ryujinx" }, { adapter: "ryujinx", adapterName: "Ryujinx", platform: L("Switch 模拟器", "Switch emulator"), ludusaviTitle: null, saves: ["{nxsave-0100770008dd8000}/**"] }, { exe: "D:\\Ryujinx\\Ryujinx.exe", adapter: "ryujinx", emulator: "Ryujinx", saves: ["{nxsave-0100770008dd8000}/**"], saveFiles: 2 });
  add("forza", "Forza Horizon 6", { kind: "xbox" }, { installedBy: "xbox" }, { source: "xbox", platform: "xbox", exe: "C:\\XboxGames\\Forza\\Content\\gamelaunchhelper.exe" });
  add("metaphor", "Metaphor: ReFantazio", {}, { installedBy: "epic" }, { source: "epic", platform: "epic", exe: "D:\\EpicGames\\Metaphor\\METAPHOR.exe" });
  add("witcher", "The Witcher: Enhanced Edition", {}, { installedBy: "gog" }, { source: "gog", platform: "gog", exe: "D:\\GOG Games\\The Witcher\\witcher.exe" });
  // A port of the same name is another version: Ryujinx's stays Ryujinx's.
  quickScan.unshift(found("recomplauncher:mhgurecomp", "Monster Hunter Generations Ultimate", "recomplauncher", { exe: "D:\\Recomp\\mhgurecomp.exe", adapter: "mhgurecomp" }));
}

// 「从云端恢复」 of a Switch's saves, with and without the game's recompilation here.
if (mockScene === "cloud-game-recomp" || mockScene === "cloud-game-switch") {
  const name = "MONSTER HUNTER GENERATIONS ULTIMATE";
  const rule = "monster-hunter-generations-ultimate";
  overview.cloudOnly.push(
    cloudGame("mhgu-switch", name, "mhgu", { kind: "console", name: "Switch", detail: null, label: null, logo: "/app-icon-small.svg" }, {
      saves: ["{nxsave-0100770008dd8000}/**"],
      ludusaviTitle: null,
      format: { kind: "switch", scope: "switch", rule, files: "switch\n{nxsave-0100770008dd8000}/**", alike: ["mhgurecomp"] },
    }),
  );
  snapshots["mhgu-switch"] = [snap("01MHGU", 60 * 5, "Switch", "manual", 5.2e6, 2)];
  if (mockScene === "cloud-game-recomp")
    overview.games.push(
      game("mhgu-recomp", "Monster Hunter Generations Ultimate", 0, "MHGU Recompiled", "D:\\Recomp\\MHGU\\mhgurecomp.exe", [], {
        adapter: "mhgurecomp",
        adapterName: "MHGU Recompiled",
        steam: null,
        health: { state: "notLinked" },
        family: "mhgu",
        format: { kind: "recomp:mhgurecomp", scope: "mhgurecomp", rule, files: null, alike: ["switch"] },
      }),
    );
}

/** Games of `quickScan` the mock library has under another key (see `scan_quick`). */
const inLibrary: Record<string, string> = {
  "steam:12345678:3220011223": "dolphin-rmge01",
  "emulator:ryujinx:default:0100770008DD8000": "ryujinx-0100770008dd8000",
  "emulator:dolphin:gc:GALE01": "dolphin-gale01",
  "xbox:Doom Eternal - PC": "doom-eternal",
};

/** Like the app's scan: a game with saves of its own in an emulator is listed under that emulator. */
function byEmulator(f: Found): Found {
  const emulator = ({ ryujinx: "Ryujinx", dolphin: "Dolphin", cemu: "Cemu" } as Record<string, string>)[f.adapter ?? ""];
  return emulator && f.saves.length > 0 ? { ...f, emulator } : f;
}

const ludusaviScan: Found[] = [
  found("ludusavi:The Witcher 3: Wild Hunt", "The Witcher 3: Wild Hunt", "ludusavi", { ludusaviTitle: "The Witcher 3: Wild Hunt", exe: "D:\\GOG Games\\The Witcher 3\\bin\\x64\\witcher3.exe", installStore: "gog", platform: "gog", saveFiles: 38, saveBytes: 412e6, saveSample: ["C:\\Users\\me\\Documents\\The Witcher 3\\gamesaves\\AutoSave_0.sav"] }),
  found("ludusavi:Hollow Knight", "Hollow Knight", "ludusavi", { ludusaviTitle: "Hollow Knight", notInstalled: true, platform: "steam", platformId: "367520", saveFiles: 6, saveBytes: 3.1e6, saveSample: ["C:\\Users\\me\\AppData\\LocalLow\\Team Cherry\\Hollow Knight\\user1.dat"] }),
  found("ludusavi:DOOM Eternal", "DOOM Eternal", "ludusavi", { ludusaviTitle: "DOOM Eternal", saveFiles: 3, saveBytes: 1.1e6, exe: "C:\\XboxGames\\Doom Eternal - PC\\Content\\gamelaunchhelper.exe", installStore: "xbox", platform: "xbox", saveSample: ["C:\\XboxGames\\GameSave\\wgs\\000901F...\\container.1"] }),
  found("ludusavi:Phantom Blade Zero", "Phantom Blade Zero", "ludusavi", { ludusaviTitle: "Phantom Blade Zero", notInstalled: true, platform: "steam", platformId: "2214410", saveFiles: 71, saveBytes: 2.5e9, saveSample: ["C:\\Users\\me\\AppData\\Local\\ProjectPBZ\\Saved\\SaveGames\\0.sav"] }),
  found("ludusavi:Counter-Strike 2", "Counter-Strike 2", "ludusavi", { ludusaviTitle: "Counter-Strike 2", notInstalled: true, steamCloud: true, platform: "steam", platformId: "730", saveFiles: 4, saveBytes: 7.3e3, saveSample: ["C:\\Program Files (x86)\\Steam\\userdata\\123\\730\\local\\cfg\\cs2_user_keys_0_slot0.vcfg"] }),
  found("ludusavi:Botany Manor", "Botany Manor", "ludusavi", { ludusaviTitle: "Botany Manor", notInstalled: true, saveFiles: 1, saveBytes: 8.6e4, saveSample: ["C:\\Users\\me\\AppData\\LocalLow\\Balloon Studios\\Botany Manor\\save.dat"] }),
  found("ludusavi:Florence", "Florence", "ludusavi", { ludusaviTitle: "Florence", notInstalled: true, platform: "xbox", saveFiles: 2, saveBytes: 3.4e3, saveSample: ["C:\\Users\\me\\AppData\\Local\\Packages\\Annapurna.Florence_x\\SystemAppData\\wgs\\0001\\container.2"] }),
  found("ludusavi:Titanfall 2", "Titanfall 2", "ludusavi", { ludusaviTitle: "Titanfall 2", exe: "C:\\Program Files\\EA Games\\Titanfall2\\Titanfall2.exe", install: "C:\\Program Files\\EA Games\\Titanfall2", installStore: "ea", platform: "ea", saveFiles: 4, saveBytes: 2.2e5, saveSample: ["C:\\Users\\me\\Documents\\Respawn\\Titanfall2\\profile\\profile.cfg"] }),
  found("ludusavi:Starfield", "Starfield", "ludusavi", { ludusaviTitle: "Starfield", saveFiles: 120, saveBytes: 2.4e9, steamCloud: true, storeGame: true }),
  found("ludusavi:No Man's Sky", "No Man's Sky", "ludusavi", { ludusaviTitle: "No Man's Sky", saveFiles: 22, saveBytes: 1.6e7, steamCloud: true, storeGame: true }),
  found("ludusavi:Zenless Zone Zero", "Zenless Zone Zero", "ludusavi", { ludusaviTitle: "Zenless Zone Zero", registryOnly: true }),
];

const folderScan: Found[] = [
  found("folder:D:\\Games\\Hades\\x64\\Hades.exe", "Hades", "folder", { exe: "D:\\Games\\Hades\\x64\\Hades.exe", install: "D:\\Games\\Hades", ludusaviTitle: "Hades" }),
  found("folder:D:\\Games\\Some Indie\\SomeIndie.exe", "Some Indie", "folder", { exe: "D:\\Games\\Some Indie\\SomeIndie.exe", install: "D:\\Games\\Some Indie" }),
];

/** The sample Steam Deck's games folder (BROWSE_TREE), scanned whole or a game's own folder. */
function deckFolder(path: string): Found[] | null {
  if (!path.startsWith("/home/deck/Games")) return null;
  const at = (name: string, exe: string, title: string | null) =>
    found(`folder:/home/deck/Games/${name}/${exe}`, name, "folder", { exe: `/home/deck/Games/${name}/${exe}`, install: `/home/deck/Games/${name}`, ...(title ? { ludusaviTitle: title } : {}) });
  const all = [at("Celeste", "Celeste.exe", "Celeste"), at("Hollow Knight", "hollow_knight.exe", "Hollow Knight"), at("Some Indie", "SomeIndie.exe", null)];
  return path === "/home/deck/Games" ? all : all.filter((f) => path.startsWith(f.install!));
}

const sgdbCovers = [art(4079546474, "p.png"), art(2661209017, "p.jpg"), art(4000695018, "p.png")];
const sgdbHeroes = [art(4079546474, "_hero.png"), art(2661209017, "_hero.png"), art(4000695018, "_hero.jpg")];
const sgdbLogos = [art(4079546474, "_logo.png"), art(2661209017, "_logo.png"), art(4000695018, "_logo.png")];
const sgdbIcons = [art(4079546474, "_icon.png"), art(2661209017, "_icon.png"), art(4000695018, "_icon.png")];
/** The game in the art picker is a Steam shortcut whose cover Ludonimbus replaced. */
const mockSteamArt: SteamArtState = { kinds: ["cover", "wide", "hero", "logo", "icon"], restorable: ["cover"] };
const sgdbPool = (kind: unknown) => (kind === "hero" || kind === "wide" ? sgdbHeroes : kind === "logo" ? sgdbLogos : kind === "icon" ? sgdbIcons : sgdbCovers);
/** Who chose each kind of a game's artwork: the cover on the laptop, the rest picked automatically. */
const mockArtChoices: Record<string, Record<string, ArtChoice>> = {
  "fe-fortunes-weave": {
    cover: { kind: "cover", by: "user", at: ago(60 * 24 * 3), device: "LAPTOP", source: sgdbCovers[1] },
    hero: { kind: "hero", by: "auto", at: null, device: "DESKTOP-MAIN", source: sgdbHeroes[1] },
    logo: { kind: "logo", by: "auto", at: null, device: "DESKTOP-MAIN", source: sgdbLogos[1] },
    icon: { kind: "icon", by: "auto", at: null, device: "DESKTOP-MAIN", source: sgdbIcons[1] },
  },
};

const delay = <T,>(v: T, ms = 250) => new Promise<T>((r) => setTimeout(() => r(v), ms));

/** Games Steam installed: one backed up, one taken over, one left to Steam (Steam Cloud not done syncing), one without Steam Cloud. */
const steamCloudApps: SteamCloudApp[] = [
  { appid: 646570, name: "Slay the Spire", key: "slay-the-spire", state: "backup", syncState: "synchronized", cloudEnabled: true, cloudUsed: true, autoSync: true },
  { appid: 1145360, name: "Hades", key: "hades", state: "managed", syncState: "synchronized", cloudEnabled: false, cloudUsed: true, autoSync: true },
  // In the library and set to 「不备份」 (the library's own samples).
  { appid: 1245620, name: "ELDEN RING", key: libraryExtras ? "elden-ring" : null, state: "steam", syncState: "synchronized", cloudEnabled: true, cloudUsed: true, autoSync: false },
  ...(libraryExtras ? [{ appid: 2896330, name: "Denshattack!", key: "denshattack-2", state: "backup" as const, syncState: "synchronized", cloudEnabled: true, cloudUsed: true, autoSync: true }] : []),
  { appid: 1716740, name: "Starfield", key: null, state: "steam", syncState: "changesincloud", cloudEnabled: true, cloudUsed: true, autoSync: false },
  { appid: 2527500, name: "MiSide", key: null, state: "steam", syncState: null, cloudEnabled: true, cloudUsed: false, autoSync: false },
  { appid: 413150, name: "Stardew Valley", key: null, state: "steam", syncState: "synchronized", cloudEnabled: true, cloudUsed: true, autoSync: false },
  // Installed here and only in the cloud in the library (a grey card): its page offers it, backed up or synced.
  ...(mockScene ? [] : [{ appid: 367520, name: "Hollow Knight", key: null, state: "steam" as const, syncState: "synchronized", cloudEnabled: true, cloudUsed: true, autoSync: false }]),
];

/** "Back up Steam games installed from now on" (Settings). */
let mockSteamAuto = false;
/** "Update the game rules automatically" (Settings › About). */
let mockRuleUpdates = true;
let mockAutostart = true;

/** Emulators on this PC that keep saves by game (no logos in the preview: they come from the programs). */
/** Where each platform installs games, as its own records and settings say (`PlatformView.libraries`). */
const mockLibraries: Record<string, string[]> = {
  epic: ["D:\\EpicGames", "C:\\Users\\me\\Epic Games"],
  xbox: ["C:\\XboxGames"],
  gog: ["D:\\GOG Games"],
  ea: ["C:\\Program Files\\EA Games"],
};

/** The game platforms: key, name, and its program on this PC (none: not installed here). */
const mockStores: Array<[string, string, string | null]> = [
  ["steam", "Steam", "C:\\Program Files (x86)\\Steam\\steam.exe"],
  ["xbox", "Xbox", "C:\\Program Files\\WindowsApps\\Microsoft.GamingApp\\XboxPcApp.exe"],
  ["epic", "Epic Games", "C:\\Users\\me\\AppData\\Local\\Epic Games\\Launcher\\EpicGamesLauncher.exe"],
  ["gog", "GOG", "C:\\Program Files (x86)\\GOG Galaxy\\GalaxyClient.exe"],
  ["ea", "EA", "C:\\Program Files\\Electronic Arts\\EA Desktop\\EA Desktop\\EADesktop.exe"],
  ["ubisoft", "Ubisoft Connect", null],
  ["rockstar", "Rockstar Games", null],
  ["amazon", "Amazon Games", null],
  ["battlenet", "Battle.net", null],
];
/** Folders chosen for a platform in the preview. */
const mockPlatformDirs: Record<string, string[]> = {};

const mockEmulators: EmulatorHere[] = [
  { key: "ryujinx", name: "Ryujinx", platform: L("Switch 模拟器", "Switch emulator"), exe: "C:\\Users\\me\\Desktop\\Switch\\ryujinx\\Ryujinx.exe", games: 3, logo: null },
  { key: "dolphin", name: "Dolphin", platform: L("GameCube / Wii 模拟器", "GameCube / Wii emulator"), exe: "D:\\Emulators\\Dolphin-x64\\Dolphin.exe", games: 2, logo: null },
  { key: "cemu", name: "Cemu", platform: L("Wii U 模拟器", "Wii U emulator"), exe: null, games: 1, logo: null },
  { key: "pcsx2", name: "PCSX2", platform: L("PS2 模拟器", "PS2 emulator"), exe: "D:\\Emulators\\PCSX2\\pcsx2-qt.exe", games: 0, logo: null },
];

/** The games with saves in one emulator's data folder. */
function mockEmulatorGames(key: string): Found[] {
  const ryu = "C:\\Users\\me\\Desktop\\Switch\\ryujinx\\Ryujinx.exe";
  const dol = "D:\\Emulators\\Dolphin-x64\\Dolphin.exe";
  const nx = (id: string, name: string, files: number, bytes: number, args = "") =>
    found(`emulator:ryujinx:default:${id}`, name, "emulator", { exe: ryu, args, adapter: "ryujinx", adapterName: `Ryujinx（${id}）`, saves: [`{nxsave-${id.toLowerCase()}}/**`], saveFiles: files, saveBytes: bytes });
  if (key === "ryujinx")
    return [
      nx("0100770008DD8000", "MONSTER HUNTER GENERATIONS ULTIMATE", 4, 6.2e6, '"C:\\Users\\me\\Desktop\\Switch\\Games\\MHGU [0100770008dd8000].nsp"'),
      nx("0100E65002BB8000", L("星露谷物语", "Stardew Valley"), 2, 4.1e5),
      nx("01006F8002326000", L("动物森友会", "Animal Crossing: New Horizons"), 3, 1.9e6),
    ];
  if (key === "dolphin")
    return [
      found("emulator:dolphin:gc:GALE01", "Super Smash Bros. Melee", "emulator", { exe: dol, adapter: "dolphin", adapterName: "Dolphin（GALE01）", saves: ["{emu}/GC/*/Card ?/01-GALE-*.gci"], saveFiles: 1, saveBytes: 4.0e4 }),
      found("emulator:dolphin:wii:RMGE01", L("超级马力欧银河", "Super Mario Galaxy"), "emulator", { exe: dol, args: '-b -e "D:\\ROMs\\Wii\\Super Mario Galaxy.rvz"', adapter: "dolphin", adapterName: "Dolphin（RMGE01）", saves: ["{emu}/Wii/title/0001000?/524d4745/data/**"], saveFiles: 2, saveBytes: 1.6e5 }),
    ];
  if (key === "cemu") return [found("emulator:cemu:default:0005000010144F00", "Splatoon", "emulator", { adapter: "cemu", adapterName: "Cemu（0005000010144F00）", saves: ["{mlc}/usr/save/00050000/10144f00/**"], saveFiles: 5, saveBytes: 2.2e6 })];
  return [];
}

// ---------------------------------------------------------------------------
// Emulators as entries of their own (emulator_*): one per emulator the
// library's games run in, as `emulibrary::reconcile` makes them, plus what
// was changed in their panels.

const mockEmuInfo: Record<string, { name: string; platform: string; data: string; perGame: boolean; portable?: boolean }> = {
  ryujinx: { name: "Ryujinx", platform: L("Switch 模拟器", "Switch emulator"), data: "C:\\Users\\me\\AppData\\Roaming\\Ryujinx", perGame: true },
  dolphin: { name: "Dolphin", platform: L("GameCube / Wii 模拟器", "GameCube / Wii emulator"), data: "C:\\Users\\me\\Documents\\Dolphin Emulator", perGame: true },
  azahar: { name: "Azahar", platform: L("3DS 模拟器", "3DS emulator"), data: "C:\\Users\\me\\AppData\\Roaming\\Azahar", perGame: true },
  pcsx2: { name: "PCSX2", platform: L("PS2 模拟器", "PS2 emulator"), data: "D:\\Emulators\\PCSX2\\memcards", perGame: false },
  eden: { name: "Eden", platform: L("Switch 模拟器", "Switch emulator"), data: "D:\\Emulators\\Eden\\user", perGame: true, portable: true },
};
const mockEmuChanged: Record<string, Partial<EmulatorEntry>> = { dolphin: { gameDirs: ["D:\\ROMs\\GameCube"], autoAdd: true } };
const mockEmuGone = new Set<string>();
const nxSaves = (id: string) => [`{nxsave-${id.toLowerCase()}}/**`, `{nxdevice-${id.toLowerCase()}}/**`];
/** Games each emulator knows that aren't in the library: found in its game folders. */
const mockEmuMore: Record<string, Array<{ id: string; variant?: string; name: string; file: string | null; saves: string[]; hasSaves?: boolean }>> = {
  ryujinx: [
    {
      id: "0100F2C0115B6000",
      name: L("塞尔达传说 王国之泪", "The Legend of Zelda: Tears of the Kingdom"),
      file: "C:\\Users\\me\\Desktop\\Switch\\Games\\ROMS\\Zelda TotK [0100F2C0115B6000][v0].nsp",
      saves: nxSaves("0100F2C0115B6000"),
      hasSaves: true,
    },
    { id: "01007EF00011E000", name: L("塞尔达传说 旷野之息", "The Legend of Zelda: Breath of the Wild"), file: "C:\\Users\\me\\Desktop\\Switch\\Games\\ROMS\\Zelda BotW [01007EF00011E000][v0].nsp", saves: nxSaves("01007EF00011E000") },
  ],
  dolphin: [{ id: "GM4E01", variant: "gc", name: "Mario Kart: Double Dash!!", file: "D:\\ROMs\\GameCube\\Mario Kart Double Dash.rvz", saves: ["{emu}/GC/*/Card ?/01-GM4E-*.gci"] }],
  eden: [
    // In the library through Ryujinx already (the same saves): shown as synced through it.
    { id: "0100770008DD8000", name: "MONSTER HUNTER GENERATIONS ULTIMATE", file: "D:\\ROMs\\Switch\\MONSTER HUNTER GENERATIONS ULTIMATE [0100770008dd8000][v0].nsp", saves: ["{nxsave-0100770008dd8000}/**"], hasSaves: true },
    { id: "01006A800016E000", name: L("超级马力欧 奥德赛", "Super Mario Odyssey"), file: "D:\\ROMs\\Switch\\Super Mario Odyssey [01006A800016E000][v0].nsp", saves: nxSaves("01006A800016E000") },
    { id: "0100E65002BB8000", name: L("星露谷物语", "Stardew Valley"), file: null, saves: ["{nxsave-0100e65002bb8000}/**"], hasSaves: true },
  ],
};

function mockEmuEntries(): EmulatorEntry[] {
  const out: EmulatorEntry[] = [];
  for (const g of overview.games) {
    if (!g.adapter || !mockEmuInfo[g.adapter] || !g.exe || mockEmuGone.has(g.adapter) || out.some((e) => e.id === g.adapter)) continue;
    out.push({ id: g.adapter, adapter: g.adapter, exe: g.exe, install: g.exe.replace(/[\\/][^\\/]+$/, ""), gameDirs: [], autoAdd: false, ignored: [], addedAt: "2026-11-20T10:00:00Z", ...mockEmuChanged[g.adapter] });
  }
  return out;
}

/** Every game an emulator knows: its games in the library, then the others its folders have. */
function mockEmuTitles(adapter: string, ignored: string[] = []): EmuTitle[] {
  const switchEmu = adapter === "ryujinx" || adapter === "eden";
  const kept = (saves: string[]) =>
    overview.games.find((g) => g.saves.join("|").toLowerCase() === saves.join("|").toLowerCase() && (g.adapter === adapter || (switchEmu && (g.adapter === "ryujinx" || g.adapter === "eden"))));
  const mine: EmuTitle[] = overview.games
    .filter((g) => g.adapter === adapter && g.saves.length > 0)
    .map((g) => ({ key: `default:${g.key.split("-").pop()!.toUpperCase()}`, id: g.key.split("-").pop()!.toUpperCase(), name: g.name, nameFrom: "emulator", file: null, args: "", hasSaves: true, game: g.key, via: null, ignored: false }));
  const more: EmuTitle[] = (mockEmuMore[adapter] ?? []).flatMap((x) => {
    const g = kept(x.saves);
    if (g && g.adapter === adapter) return [];
    return [
      {
        key: `${x.variant ?? "default"}:${x.id}`,
        id: x.id,
        name: x.name,
        nameFrom: x.file ? "fileName" : "emulator",
        file: x.file,
        args: x.file ? `"${x.file}"` : "",
        hasSaves: !!x.hasSaves,
        game: g?.key ?? null,
        via: g ? mockEmuInfo[g.adapter!]?.name ?? g.adapterName : null,
        ignored: false,
      } satisfies EmuTitle,
    ];
  });
  return [...mine, ...more].map((x) => ({ ...x, ignored: ignored.includes(x.key) })).sort((a, b) => a.name.localeCompare(b.name));
}

function mockEmuViews(): EmulatorView[] {
  return mockEmuEntries().map((entry) => {
    const info = mockEmuInfo[entry.adapter];
    const games = overview.games.filter((g) => g.adapter === entry.adapter && g.exe === entry.exe);
    return {
      entry,
      name: info.name,
      platform: info.platform,
      exeExists: true,
      data: info.data,
      portable: !!info.portable,
      perGame: info.perGame,
      games: games.map((g) => g.key),
      whole: games.find((g) => g.saves.length === 0)?.key ?? null,
      logo: null,
    };
  });
}

/** A picked folder or program: Eden (portable) by its name, PCSX2 by its name, else Ryujinx. */
function mockEmuProbe(path: string): Probe {
  const adapter = /eden/i.test(path) ? "eden" : /pcsx2/i.test(path) ? "pcsx2" : /dolphin/i.test(path) ? "dolphin" : "ryujinx";
  const info = mockEmuInfo[adapter];
  const entry = mockEmuEntries().find((e) => e.adapter === adapter);
  const exe = entry?.exe ?? (adapter === "eden" ? "D:\\Emulators\\Eden\\eden.exe" : adapter === "pcsx2" ? "D:\\Emulators\\PCSX2\\pcsx2-qt.exe" : path);
  return {
    adapter,
    name: info.name,
    platform: info.platform,
    exe,
    install: exe.replace(/[\\/][^\\/]+$/, ""),
    data: info.data,
    portable: !!info.portable,
    perGame: info.perGame,
    existing: entry?.id ?? null,
    titles: info.perGame ? mockEmuTitles(adapter, entry?.ignored) : [],
  };
}

function mockSteamStatus(key: string): SteamCloudStatus {
  const a = steamCloudApps.find((x) => x.key === key);
  return {
    mode: a?.state ?? "backup",
    syncState: a ? a.syncState : "synchronized",
    synchronized: (a ? a.syncState : "synchronized") === "synchronized",
    cloudEnabled: a?.cloudEnabled ?? true,
    cloudUsed: a?.cloudUsed ?? true,
    globalEnabled: true,
    steamRunning: true,
    wrapper: a?.state === "managed" && !mockNoWrapper.has(key) ? "ok" : null,
    // A Steam plugin is connected (not in the docs screenshots, which show the manual steps).
    plugin: mockScene ? null : { cloud: true, launchOptions: true, artwork: true, shortcutIcon: true, collections: true, collectionSwitches: true, addShortcut: true, shortcutName: true },
  };
}

/** What the Steam plugin does in Steam once the user let it: the game's switch. */
function mockPluginCloud(key: string, on: boolean) {
  const a = steamCloudApps.find((x) => x.key === key);
  if (a && !mockScene) a.cloudEnabled = on;
}

/** Games taken over without the wrapper in their launch options. */
const mockNoWrapper = new Set<string>();

/** `GameView.store` of a game in the mock library. */
function mockStore(g: GameView): GameView["store"] {
  const a = steamCloudApps.find((x) => x.key === g.key);
  if (!a) return null;
  const managed = a.state === "managed";
  return { appid: a.appid, mode: managed ? "managed" : g.autoSync ? "backup" : "steam", wrapper: managed && !mockNoWrapper.has(g.key) };
}

/**
 * Versions installed here that aren't in the library (`other_installs`):
 * Steam's games not added yet, and the Steam version of the Xbox game DOOM
 * Eternal (not in the docs screenshots).
 */
function mockInstalls(key: string | null): OtherInstall[] {
  const norm = (n: string) => n.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
  const all = [...overview.games, ...overview.cloudOnly];
  const of = all.find((g) => g.key === key);
  const names = new Set(all.filter((g) => of && g.family === of.family).map((g) => norm(g.name)));
  const extra = mockScene
    ? []
    : [
        { appid: 782330, name: "DOOM Eternal" },
        { appid: 367520, name: "Hollow Knight" },
      ];
  // Which game each is a version of (the backend goes by Ludusavi titles and ids; Stardew Valley's Steam version is the Switch game's by its rule).
  const familyOf = (appid: number, name: string) =>
    appid === 413150 ? all.find((g) => g.key === "ryujinx-0100e65002bb8000")?.family ?? null : all.find((g) => norm(g.name) === norm(name))?.family ?? null;
  return [...extra.filter((e) => !all.some((g) => g.key === `steam-${e.appid}`)), ...steamCloudApps.filter((a) => !a.key)].map((a) => {
    const family = familyOf(a.appid, a.name);
    return {
      id: `steam:${a.appid}`,
      name: a.name,
      store: "steam",
      storeName: "Steam",
      logo: null,
      same: names.has(norm(a.name)) || (!!of && family === of.family),
      family,
      group: family ?? `steam:${a.appid}`,
      format: { kind: "steam", scope: "pc", rule: a.appid === 413150 ? "stardew-valley" : null, files: null },
    };
  });
}

/** The line of a Switch's player in the cloud, and the saves there (`player_saves`): Stardew Valley's. */
const STARDEW_PLAYER = "nx-0100e65002bb8000~switch-robin";
if (!mockScene) snapshots[STARDEW_PLAYER] = [snap("01SDVNX", 60 * 26, "Switch", "auto-exit", 1_310_000, 3, { platform: "switch" })];
function mockPlayers(): PlayerSaves[] {
  const g = overview.games.find((x) => x.key === STARDEW_NX);
  if (!g || mockScene) return [];
  const files = "switch\n{nxsave-0100e65002bb8000}/**";
  return [{ key: STARDEW_PLAYER, name: g.name, player: `Switch · ${L("小明", "Robin")}`, family: g.family, format: { kind: "switch", scope: "switch", rule: "stardew-valley", files }, version: "stardew/switch-robin", insteadOf: null }];
}

/** Conversions into games outside the library kept on this PC (`kept_conversions`). */
const mockKept: KeptConversion[] = [];

/** Adds a version installed here as the backend would: a game Steam installed comes in backup only. */
function mockAddInstall(id: string): string {
  const appid = Number(id.replace("steam:", ""));
  const listed = steamCloudApps.find((a) => a.appid === appid);
  if (listed) return mockSteamAdd([appid])[0].key!;
  const key = `steam-${appid}`;
  const twin = overview.games.find((g) => g.key === "doom-eternal");
  overview.games.push({
    ...twin!,
    key,
    exe: "D:\\SteamLibrary\\steamapps\\common\\DOOMEternal\\DOOMEternalx64vk.exe",
    lastCheck: null,
    lastSyncAt: null,
    lastSyncedDevice: null,
    source: { kind: "pc", name: null, detail: null, label: null, logo: null },
  });
  steamCloudApps.push({ appid, name: "DOOM Eternal", key, state: "backup", syncState: "synchronized", cloudEnabled: true, cloudUsed: true, autoSync: true });
  return key;
}

/** Adds games Steam installed to the mock library, backup only. */
function mockSteamAdd(appids: number[]): SteamCloudDone[] {
  return appids.map((appid) => {
    const a = steamCloudApps.find((x) => x.appid === appid);
    if (!a) return { appid, key: null, error: L("Steam 里没有装这个游戏", "This game isn't installed in Steam"), savesUnknown: false };
    a.key ??= a.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
    if (a.state === "steam") a.state = a.cloudUsed ? "backup" : "managed";
    // The backend puts it in the save library (the docs' scenes keep their library as it is).
    const key = a.key;
    // A grey card of it is this game again now.
    overview.cloudOnly = overview.cloudOnly.filter((c) => c.key !== key);
    if (!mockScene && !overview.games.some((g) => g.key === key)) {
      checks[key] = report(key, "notUploaded", 3, 12000);
      overview.games.push(
        game(key, a.name, 0, "", `D:\\SteamLibrary\\steamapps\\common\\${a.name}\\${a.name}.exe`, ["{ludusavi}"], {
          adapter: null,
          adapterName: null,
          platform: null,
          ludusaviTitle: a.name,
          steam: null,
          health: { state: "notLinked" },
          art: { cover: null, wide: null, hero: null, logo: null, icon: null },
          source: { kind: "pc", name: null, detail: null, label: null, logo: null },
          lastSyncAt: null,
          lastSyncedDevice: null,
        }),
      );
    }
    return { appid, key: a.key, error: null, savesUnknown: false };
  });
}

/** `mockSteamAdd`, but for MiSide: where it keeps its saves isn't known. */
function mockSteamAddKnown(appids: number[]): SteamCloudDone[] {
  const unknown = L("还不知道「MiSide」的存档在哪里，请先指定存档位置", `It's not known yet where "MiSide" keeps its saves. Choose the save location first`);
  return appids.flatMap((appid) => (appid === 2527500 && !mockScene ? [{ appid, key: null, error: unknown, savesUnknown: true }] : mockSteamAdd([appid])));
}

/** Takes a game over as the backend would, or refuses with its error code. */
function mockSteamTakeOver(key: string, wrapper = true): SteamCloudStatus {
  const a = steamCloudApps.find((x) => x.key === key);
  if (a && a.cloudUsed && a.syncState !== "synchronized")
    throw L("STEAM_NOT_SYNCED: Steam 上次没有和云端同步完。请打开 Steam 等它同步完成，然后再接管", "STEAM_NOT_SYNCED: Steam didn't finish syncing with Steam Cloud last time. Start Steam and let it finish, then take it over");
  if (a?.cloudUsed && a.cloudEnabled)
    throw L("STEAM_CLOUD_ON: Steam 云存档还开着。请在 Steam 里右键这个游戏 → 属性 → 通用，关掉它，然后再接管", "STEAM_CLOUD_ON: Steam Cloud is still on. In Steam, right-click the game → Properties → General and turn it off, then take it over");
  if (a) a.state = "managed";
  if (wrapper) mockNoWrapper.delete(key);
  else mockNoWrapper.add(key);
  const g = overview.games.find((x) => x.key === key);
  if (g) g.autoSync = true;
  return mockSteamStatus(key);
}

let mockHandheldMode: HandheldMode = "auto";
// `?scene=settings-switch`: turned on, a Switch paired that reaches the cloud itself.
const nxScene = mockScene === "settings-switch";
const mockNx = {
  enabled: nxScene,
  running: false,
  address: "192.168.1.20",
  port: 47716,
  fingerprint: "b4bdeea64b1574511583648318fb8953f8ca4905d04b4a460ede11ce11d6d454",
  devices: [
    {
      id: "sw-1",
      name: "Switch",
      pairedAt: new Date(Date.now() - 86400000).toISOString(),
      lastSeen: new Date(Date.now() - 3600000).toISOString(),
      users: [
        { uid: "0123456789abcdef0123456789abcde1", nickname: "Shupian", sync: true, separate: false, line: "Switch · Shupian" },
        { uid: "0123456789abcdef0123456789abcde2", nickname: "Kid", sync: false, separate: false, line: "Switch · Kid" },
      ],
      direct: nxScene,
      google: nxScene,
      inbox: (nxScene ? { at: new Date(Date.now() - 4 * 60000).toISOString(), taken: 1, refused: 0, exported: 2 } : null) as {
        at: string;
        taken: number;
        refused: number;
        exported: number;
      } | null,
      // `?scene=library-switch-inbox`: two backups wait in its inbox.
      waiting: nxScene || mockScene === "library-switch-inbox" ? 2 : 0,
    },
  ],
  pairingCode: null as string | null,
  error: null,
  directUnsupported: null as string | null,
  cloudKind: "googleDrive",
};


// The playtime panel's sample data: one game's clocks, what the user left out and added.
const mockPlaytimeState = new Map<string, { out: Set<string>; links: Array<{ source: string; title: string }> }>();
function mockPlaytimeEntry(key: string) {
  let e = mockPlaytimeState.get(key);
  if (!e) mockPlaytimeState.set(key, (e = { out: new Set(), links: [] }));
  return e;
}
const mockPlaytimeOut = (key: string) => mockPlaytimeEntry(key).out;
const mockPlaytimeLinks = (key: string) => mockPlaytimeEntry(key).links;
function mockPlaytimeDetail(key: string) {
  const g = overview.games.find((x) => x.key === key);
  const total = g?.playtime.totalSecs || 36000;
  const out = mockPlaytimeOut(key);
  const linkSecs: Record<string, number> = { "1145360": 61200, "3000000001": 5400, "413150": 900, "1717113201": 7200 };
  const clocks = [
    { id: "steam|12345678|504230", source: "steam", name: "Steam", title: "504230", titleName: g?.name ?? "Celeste", device: null, secs: Math.round(total * 0.6), excluded: false, linked: false },
    { id: "steam|12345678|999999", source: "steam", name: "Steam", title: "999999", titleName: "Celeste Demo", device: null, secs: 1800, excluded: false, linked: false },
    { id: "ryujinx|@d1|0100abcd00001000", source: "ryujinx", name: "Ryujinx", title: "0100abcd00001000", titleName: null, device: "LAPTOP", secs: Math.round(total * 0.3), excluded: false, linked: false },
    ...mockPlaytimeLinks(key).map((l) => ({ id: `${l.source}|12345678|${l.title}`, source: l.source, name: l.source === "steam" ? "Steam" : "Xbox", title: l.title, titleName: null, device: null, secs: linkSecs[l.title] ?? 600, excluded: false, linked: true })),
  ].map((c) => ({ ...c, excluded: out.has(c.id) }));
  const tracked = Math.round(total * 0.1);
  const counted = clocks.filter((c) => !c.excluded).reduce((n, c) => n + c.secs, 0);
  return {
    totalSecs: counted + tracked,
    clocks: clocks.sort((a, b) => Number(a.excluded) - Number(b.excluded) || b.secs - a.secs),
    trackedSecs: tracked,
    devices: [
      { device: "d0", deviceName: "DESKTOP-MAIN", secs: tracked, lastPlayed: null, thisDevice: true },
      { device: "d1", deviceName: "LAPTOP", secs: Math.round(total * 0.3), lastPlayed: null, thisDevice: false },
    ],
  };
}

export async function mockInvoke(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
  const key = args.key as string;
  switch (cmd) {
    case "get_overview": {
      // A copy, so the interface sees the changes the mock commands make.
      const o: Overview = JSON.parse(JSON.stringify(overview));
      if (noCloudScene) o.cloud = { id: "none", kind: "none", label: null, error: null };
      if (guideScene) o.games = JSON.parse(JSON.stringify(guideGames));
      if (mockScene === "settings-cloud-folder") o.cloud = { id: "folder", kind: "localFolder", label: "D:\\Cloud\\Ludonimbus", error: null };
      if (mockScene === "game-detail-pending") {
        const g = o.games.find((x) => x.key === "zelda-oot-longshot")!;
        g.pending = 2;
      }
      const unplacedGame = o.games.find((x) => x.key === "celeste");
      if (mockUnplaced && unplacedGame) unplacedGame.unplaced = mockUnplaced;
      for (const g of o.games) {
        g.store = mockStore(g);
        // Like overview.rs: Steam's own games say Steam installed them.
        if (g.store) g.installedBy = "steam";
      }
      markCurrent(o);
      o.collections = mockCollections();
      return delay(o, 150);
    }
    case "set_sync_paused": {
      overview.paused = args.paused ? { since: new Date().toISOString() } : null;
      return delay(overview.paused, 100);
    }
    case "get_language": {
      // ?lang=en / ?lang=zh-CN picks the language of the browser preview (docs screenshots).
      const fromUrl = new URLSearchParams(location.search).get("lang");
      if (fromUrl) return fromUrl;
      try {
        return localStorage.getItem("ln.lang") ?? "system";
      } catch {
        return "system";
      }
    }
    case "get_onboarding":
      // ?guide shows the first-run guide in the browser preview.
      return delay<Onboarding>({ doneAt: new URLSearchParams(location.search).has("guide") || mockScene.startsWith("guide-") ? null : ago(60), usage: [] });
    case "finish_onboarding":
      return delay(undefined, 50);
    case "set_language":
      try {
        localStorage.setItem("ln.lang", args.language as string);
      } catch {
        /* ignore */
      }
      return delay(undefined, 50);
    case "check_game":
      if (mockScene === "game-detail-pending" && key === "zelda-oot-longshot")
        return delay<StatusReport>({ ...checks[key], status: "offline", message: L("云端暂时无法访问：网络连接超时", "The cloud can't be reached right now: connection timed out") }, 400);
      return delay(checks[key], 400);
    case "sync_game":
    case "backup_game": {
      if (guideScene && checks[key]) {
        const c = checks[key];
        // The guide's first backup is in the cloud now; a second device took the cloud's saves.
        if (cmd === "backup_game") snapshots[key] = [snap("01FIRST", 0, "DESKTOP-MAIN", "manual", c.localSize, c.localFiles, { comment: String(args.comment ?? "") })];
        const head = snapshots[key]?.[0];
        checks[key] = report(key, "synced", head?.fileCount ?? c.localFiles, head?.totalSize ?? c.localSize);
        if (cmd === "sync_game" && secondDeviceScene) return delay<Outcome>({ kind: "pulled", id: head?.id ?? "01NEW", device: "LAPTOP", createdAt: head?.createdAt ?? ago(0) }, 500);
      }
      // A side picked: the cloud's version shown is taken. Otherwise what changed here is uploaded.
      const seen = args.seen as { cloud: string } | null | undefined;
      const shown = historyOf(key).find((s) => s.id === seen?.cloud);
      if (cmd === "sync_game" && args.resolution === "cloud" && shown) {
        // Restored from a grey card: the saves here are the cloud's now.
        if (checks[key]?.status === "canRestore") checks[key] = report(key, "synced", shown.fileCount, shown.totalSize);
        return delay<Outcome>({ kind: "pulled", id: shown.id, device: shown.deviceName, createdAt: shown.createdAt }, 700);
      }
      return delay<Outcome>({ kind: "uploaded", id: "01NEW" }, 700);
    }
    case "upload_game": {
      // What changed here goes up; a game the mock has no status for is in sync. Nothing is written into its saves.
      const c = checks[key];
      const up = c?.status === "localChanged" || c?.status === "notUploaded";
      if (!c || up) checks[key] = report(key, "synced", c?.localFiles ?? 3, c?.localSize ?? 12000);
      return delay<UploadResult>({ kind: "done", outcome: up ? { kind: "uploaded", id: "01UPLOADED" } : { kind: "upToDate" }, check: checks[key] }, 300);
    }
    case "game_sync":
      return delay<GameSync>({ row: mockSync(key), platform: mockPlatforms[key] ?? "pc", platforms: platformMarks }, 200);
    case "turn_sync": {
      turned.set(`${key}/${args.version}`, !!args.on);
      // The other version was played on its own: which progress to keep is asked.
      const cloud = mockSources(key).find((s) => versionOf[s.id] === args.version)?.snapshots[0];
      const own = snapshots[key]?.[0];
      if (!args.on || !cloud || !own) return delay<Outcome>({ kind: "upToDate" }, 900);
      syncedId[key] = own.id;
      const now: StatusReport = { ...report(key, "conflict", own.fileCount, own.totalSize), head: cloud, whoChanged: "both" };
      checks[key] = now;
      return delay<Outcome>({ kind: "conflict", localFiles: now.localFiles, localSize: now.localSize, localHash: now.localHash ?? "", localAt: now.localAt ?? null, cloud, whoChanged: "both", olderApp: null }, 900);
    }
    case "set_auto_sync": {
      const g = overview.games.find((x) => x.key === key);
      if (args.on) mockAuto.add(key);
      else mockAuto.delete(key);
      if (g) g.auto = { ...g.auto, on: !!args.on };
      return delay(undefined, 300);
    }
    case "launch_game":
      return delay(undefined, 300);
    case "wake_background":
      return delay(undefined);
    case "xbox_status":
      return delay<XboxStatus>({ ...mockXbox });
    case "xbox_sign_in_start":
      mockXboxCancelled = false;
      return delay<XboxDeviceCode>({ userCode: "F7KQ-2M9D", verificationUri: "https://www.microsoft.com/link", expiresIn: 900 }, 400);
    case "xbox_sign_in_wait": {
      // The user enters the code on Microsoft's page a few seconds later.
      await delay(undefined, 4000);
      if (mockXboxCancelled) throw new Error(L("已取消", "Cancelled"));
      Object.assign(mockXbox, { account: { gamertag: "NimbusPlayer", xuid: "2535400000000000" }, fetchedAt: new Date().toISOString(), titles: 37, inLibrary: 2 });
      return { ...mockXbox };
    }
    case "xbox_sign_in_cancel":
      mockXboxCancelled = true;
      return delay(undefined);
    case "xbox_sign_out":
      Object.assign(mockXbox, { account: null, fetchedAt: null, titles: 0, inLibrary: 0 });
      return delay<XboxStatus>({ ...mockXbox }, 300);
    case "epic_status":
      return delay<EpicStatus>({ ...mockEpic });
    case "epic_sign_in": {
      // The user signs in in Epic's window a few seconds later.
      mockEpicCancelled = false;
      await delay(undefined, 4000);
      if (mockEpicCancelled) throw new Error(L("已取消 Epic 登录", "Epic sign-in cancelled"));
      Object.assign(mockEpic, { account: { displayName: "NimbusPlayer", accountId: "0123456789abcdef0123456789abcdef" }, fetchedAt: new Date().toISOString(), games: 12, inLibrary: 1 });
      return { ...mockEpic };
    }
    case "epic_sign_in_cancel":
      mockEpicCancelled = true;
      return delay(undefined);
    case "epic_sign_out":
      Object.assign(mockEpic, { account: null, fetchedAt: null, games: 0, inLibrary: 0 });
      return delay<EpicStatus>({ ...mockEpic }, 300);
    case "epic_refresh":
      mockEpic.fetchedAt = new Date().toISOString();
      return delay<EpicStatus>({ ...mockEpic }, 900);
    case "xbox_refresh":
      mockXbox.fetchedAt = new Date().toISOString();
      return delay<XboxStatus>({ ...mockXbox }, 900);
    case "game_devices":
      return delay<GameDevices>({ devices: mockGameDevices[key] ?? [], platforms: platformMarks }, 150);
    case "device_games":
      return delay<DeviceGames[]>([
        { id: "d-mock", added: 14, installed: 3 },
        { id: "d-laptop", added: 6, installed: 0 },
      ]);
    case "use_game_line":
      lineOf[key] = args.kind === "shared" ? "main" : args.kind === "independent" ? "own" : String(args.line);
      return delay<Outcome>({ kind: "upToDate" }, 500);
    case "other_saves": {
      // The newest save of each line this PC doesn't follow.
      const saves: OtherSave[] = [];
      const at = lineOf[key] ?? "main";
      const head = (snapshots[key] ?? []).find((s) => s.id === headOf(key));
      if (at !== "main" && head) saves.push({ line: "main", name: "", shared: true, snapshot: head });
      if (key === "zelda-oot-longshot" && at !== kidLine().id) saves.push({ line: kidLine().id, name: kidLine().name, shared: false, snapshot: kidSave() });
      return delay<OtherSaves>({ saves, platforms: platformMarks }, 250);
    }
    case "save_sources": {
      const sources = otherSources(key);
      const here = historyOf(key).find((s) => s.id === (syncedId[key] ?? headOf(key))) ?? null;
      // The newest save of another version, when newer than the one here and not waved off.
      const candidates = sources.filter((s) => s.kind === "version" && s.take.kind !== "never" && s.snapshots[0]?.head);
      const best = candidates.sort((a, b) => b.snapshots[0].createdAt.localeCompare(a.snapshots[0].createdAt))[0];
      const newer =
        best && (!here || best.snapshots[0].createdAt > here.createdAt) && !newerDismissed.has(best.snapshots[0].id)
          ? { source: best, snapshot: best.snapshots[0], here, hereName: hereNameOf(key) }
          : undefined;
      return delay<SaveSources>(
        { sources, platforms: platformMarks, newer, hereName: hereNameOf(key), herePlatform: mockPlatforms[key] ?? "pc" },
        250,
      );
    }
    case "restore_snapshot":
    case "take_save":
    case "undo_replace": {
      // The chosen save becomes a new, newest one made here; what was here can be taken back.
      const list = snapshots[key] ?? [];
      const g = overview.games.find((x) => x.key === key);
      const from = cmd === "undo_replace" ? list.find((x) => x.id === undoTo[key])! : (historyOf(key).find((x) => x.id === args.id) ?? kidSave());
      undoTo[key] = syncedId[key] ?? headOf(key) ?? "";
      if (g) g.replaced = { device: from.deviceName, at: new Date().toISOString() };
      const id = `01NEW${++made}`;
      snapshots[key] = [
        { ...from, id, createdAt: new Date().toISOString(), deviceId: "d-mock", deviceName: "DESKTOP-MAIN", trigger: "restore", comment: "", locked: false, head: undefined, side: undefined },
        ...list,
      ];
      delete syncedId[key];
      return delay<Outcome>({ kind: "uploaded", id }, 600);
    }
    case "set_snapshot": {
      const s = (snapshots[key] ?? []).find((x) => x.id === args.id);
      if (s && args.locked != null) s.locked = Boolean(args.locked);
      if (s && args.comment != null) s.comment = String(args.comment);
      return delay(undefined);
    }
    case "export_snapshot":
      return delay(`C:\\Users\\me\\Downloads\\${overview.games.find((g) => g.key === key)?.name ?? key}.lnsave`, 300);
    case "import_shared_save": {
      // A friend's save: beside the history, kept, from no device of this account.
      const list = (snapshots[key] ??= []);
      const like = list[0];
      const id = `shared${list.length}`;
      list.push({
        ...(like ?? {}),
        id,
        deviceId: "shared",
        deviceName: L("分享", "Shared"),
        createdAt: new Date().toISOString(),
        trigger: "shared",
        comment: L("分享的存档", "Shared save"),
        locked: true,
        side: true,
        head: false,
        contentHash: id,
      } as SnapshotSummary);
      return delay(id, 600);
    }
    case "screenshot_gallery":
      return delay(mockGallery(key), 300);
    case "screenshot_fetch":
      return delay(shotImage(String(args.name), Boolean(args.thumb)), 200);
    case "screenshot_sync":
      return delay<ScreenshotReport>({ uploaded: 1, downloaded: 2, failed: 0 }, 900);
    case "screenshot_reveal":
      return delay(undefined);
    case "list_snapshots":
      return delay<SnapshotList>({
        snapshots: historyOf(key),
        headId: headOf(key),
        // The PC's newest save is too new for the emulator's game: this device is a version behind.
        lastSyncedId: key === STARDEW_NX ? "01SDV1" : (syncedId[key] ?? headOf(key)),
        platforms: platformMarks,
        tooNew: key === STARDEW_NX ? ["01SDV2"] : undefined,
        unsent: unsent[key],
        line: overview.games.some((g) => g.key === key) ? ((lineOf[key] ?? "main") === "main" ? "shared" : lineOf[key] === "own" ? "own" : "follow") : null,
      });
    case "export_unsent":
      return delay(`C:\\Users\\me\\Desktop\\${args.id}.zip`);
    case "dismiss_unsent":
      unsent[key] = (unsent[key] ?? []).filter((u) => u.id !== args.id);
      return delay(undefined);
    case "delete_snapshot": {
      const list = snapshots[key] ?? [];
      const s = list.find((x) => x.id === args.id);
      if (s) {
        snapshots[key] = list.filter((x) => x !== s);
        trash[key] = [{ snapshot: s, deletedAt: new Date().toISOString(), deletedBy: "DESKTOP-MAIN" }, ...(trash[key] ?? [])];
      }
      return delay(undefined);
    }
    case "delete_snapshots": {
      // As the cloud does: the newest and kept versions stay.
      const list = snapshots[key] ?? [];
      const ids = new Set(args.ids as string[]);
      const newest = list.find((x) => !x.side)?.id;
      const go = list.filter((x) => ids.has(x.id) && !x.locked && x.id !== newest);
      snapshots[key] = list.filter((x) => !go.includes(x));
      trash[key] = [...go.map((s) => ({ snapshot: s, deletedAt: new Date().toISOString(), deletedBy: "DESKTOP-MAIN" })), ...(trash[key] ?? [])];
      const refused = ids.size - go.length;
      return delay({ done: go.length, refused, reason: refused ? L("不能删除最新版本和保留的存档", "The latest version and kept saves can't be deleted") : null }, 500);
    }
    case "keep_snapshots": {
      const ids = new Set(args.ids as string[]);
      for (const s of snapshots[key] ?? []) if (ids.has(s.id)) s.locked = Boolean(args.kept);
      return delay({ done: ids.size, refused: 0, reason: null }, 400);
    }
    case "deleted_snapshots":
      return delay(trash[key] ?? []);
    case "restore_deleted_snapshot":
    case "purge_deleted_snapshot": {
      const t = (trash[key] ?? []).find((x) => x.snapshot.id === args.id);
      trash[key] = (trash[key] ?? []).filter((x) => x !== t);
      const restore = cmd === "restore_deleted_snapshot" && t;
      if (restore) snapshots[key] = [...(snapshots[key] ?? []), { ...t.snapshot, locked: true }].sort((a, b) => b.createdAt.localeCompare(a.createdAt));
      return delay(restore ? true : undefined);
    }
    case "get_snapshot": {
      const s = (snapshots[key] ?? []).find((x) => x.id === args.id)!;
      return delay<SnapshotMeta>({ ...s, game: key, roots: {}, appVersion: "0.1.0", files: [{ path: "install/save/slot_00/progress.sav", size: 162099, hash: "", mtime: now / 1000 }] });
    }
    case "local_files":
      // The guide's first game (Hollow Knight, from Ludusavi's database).
      if (guideScene)
        return delay<LocalFiles>({
          files: [
            { logical: "data/user1.dat", size: 1_480_000, mtime: now / 1000 - 3600 * 20 },
            { logical: "data/user1.dat.bak1", size: 1_470_000, mtime: now / 1000 - 3600 * 46 },
            { logical: "data/user2.dat", size: 96_000, mtime: now / 1000 - 3600 * 24 * 30 },
            { logical: "data/shared.dat", size: 12_400, mtime: now / 1000 - 3600 * 20 },
            { logical: "data/user1_1.4.3.2.dat", size: 1_200, mtime: now / 1000 - 3600 * 24 * 90 },
            { logical: "data/user3.dat", size: 2_100, mtime: now / 1000 - 3600 * 24 * 120 },
          ],
          roots: { data: "C:\\Users\\me\\AppData\\LocalLow\\Team Cherry\\Hollow Knight" },
          gameFile: null,
        });
      return delay<LocalFiles>({
        files: [
          { logical: "install/save/account/0100000000000000706d635257464546/000/Auto", size: 30822, mtime: now / 1000 - 3600 },
          { logical: "install/save/account/0100000000000000706d635257464546/000/Global", size: 64, mtime: now / 1000 - 3600 },
        ],
        roots: { install: "C:\\Users\\me\\Desktop\\Switch\\fefw-recomp-0.2.7" },
        // An emulator game also shows the game file it starts with.
        gameFile: key.startsWith("dolphin-") || key.startsWith("ryujinx-") ? "D:\\ROMs\\Wii\\Super Mario Galaxy.rvz" : null,
      });
    case "steam_accounts":
      return delay<SteamAccounts>({
        accounts: [
          { id: "12345678", persona: "player", accountName: null, mostRecent: true, shortcutCount: 3 },
          { id: "87654321", persona: "player-2", accountName: null, mostRecent: false, shortcutCount: 1 },
        ],
        selected: "12345678",
        root: "C:\\Program Files (x86)\\Steam",
      });
    case "steam_shortcuts":
      return delay<ShortcutView[]>(
        overview.games.map((g) => ({
          account: "12345678",
          appid: g.steam!.appid,
          name: g.name,
          nameCorrupted: false,
          suggestedName: g.name,
          exe: g.exe ?? "",
          startDir: g.install ?? "",
          launchOptions: "",
          adapter: g.adapter,
          adapterName: g.name,
          saves: [],
          addedKey: g.key === "bloodborne-lantern" ? null : g.key,
          wrappedKey: null,
          cover: g.art.cover,
          icon: g.art.icon,
        })),
      );
    case "get_settings": {
      const s: Settings = {
        deviceId: "d-mock",
        deviceName: "DESKTOP-MAIN",
        retention: { keepRecent: 20, keepDailyDays: 30 },
        networkTimeoutSecs: 8,
        steamRoot: "C:\\Program Files (x86)\\Steam",
        steamRootCustom: false,
        steamAccount: "12345678",
        cloud: { kind: "googleDrive", clientId: "", clientSecret: "", folder: "Ludonimbus", account: "player@example.com" },
        previousCloud: { kind: "localFolder", name: L("本地 / 同步文件夹（D:\\Cloud\\Ludonimbus）", "Local / synced folder (D:\\Cloud\\Ludonimbus)") },
        googleBuiltin: true,
        // The big screen's code sign-in: a release with the TV client.
        googleTv: true,
        baiduBuiltin: false,
        baiduAppName: "Ludonimbus",
        dataDir: "C:\\Users\\me\\AppData\\Roaming\\Ludonimbus",
        runnerPath: "C:\\Users\\me\\AppData\\Local\\Ludonimbus\\ludonimbus-run.exe",
        runnerExists: true,
        ludusavi: "ludusavi 0.31.0",
        version: "1.0.0",
        screenshots: "sync",
        independentSaves: false,
        crossSync: true,
        launchWaitSecs: 10,
        exitWaitSecs: 10,
        waitForUpload: false,
        cloudNewerNotifications: true,
        backupWhilePlaying: mockScene.startsWith("handheld") ? true : null,
        steamAutoBackup: mockSteamAuto,
        ruleUpdates: mockRuleUpdates,
        rulesVersion: 1764633600,
        autostart: mockAutostart,
      };
      if (mockScene && mockScene !== "settings-cloud-migrate") s.previousCloud = null;
      if (noCloudScene) s.cloud = { kind: "none" };
      if (mockScene === "settings-cloud-folder") s.cloud = { kind: "localFolder", path: "D:\\Cloud\\Ludonimbus" };
      return delay(s);
    }
    case "cloud_test":
      return delay<AccountInfo>({ label: "https://dav.jianguoyun.com/dav/Ludonimbus", used: 1.2e9, total: 3e9 });
    case "cloud_connect":
      return delay("https://dav.jianguoyun.com/dav/Ludonimbus");
    case "cloud_migrate":
      return delay<MigrateReport>({ games: 3, copied: 42, skipped: 0, bytes: 6.4e8 }, 1500);
    case "cloud_connect_baidu":
      return delay(L("玩家", "player"), 4000);
    case "openlist_status":
      return delay<OpenListInfo>({
        installed: false,
        version: "v4.2.10",
        size: 59999218,
        url: "https://github.com/OpenListTeam/OpenList/releases/download/v4.2.10/openlist-windows-amd64.zip",
        asset: "openlist-windows-amd64.zip",
        project: "https://github.com/OpenListTeam/OpenList",
        license: "AGPL-3.0",
      });
    case "openlist_install":
      return delay(undefined, 1500);
    case "openlist_pick_zip":
      return delay(null);
    case "cloud_connect_quark":
      return delay(L("夸克网盘 · Ludonimbus", "Quark · Ludonimbus"), 3000);
    case "cloud_connect_baidu_openlist":
      return delay(L("百度网盘 · Ludonimbus", "Baidu Netdisk · Ludonimbus"), 3000);
    case "cloud_connect_google_device":
      // The code the big screen shows, then Google's answer once "entered" on a phone.
      setTimeout(
        () =>
          window.dispatchEvent(
            new CustomEvent(mockEventName("google-device-code"), { detail: { userCode: "WXYZ-ABCD", verificationUrl: "https://www.google.com/device", expiresIn: 1800 } }),
          ),
        300,
      );
      return delay("player@example.com", 60000);
    case "browse_dir":
      return delay(mockBrowse((args.path as string | null) ?? null, (args.exts as string[] | null) ?? null), 150);
    case "qr_svg":
      return delay(mockQr(String(args.text ?? "")));
    case "cloud_cancel_login":
      return delay(undefined);
    case "cloud_dismiss_previous":
      return delay(undefined);
    case "cloud_account":
      if (mockScene === "settings-cloud-folder") return delay<AccountInfo>({ label: "D:\\Cloud\\Ludonimbus", used: null, total: null });
      return delay<AccountInfo>({ label: "player@example.com", used: 3.2e9, total: 15e9 });
    case "list_devices":
      return delay<DeviceInfo[]>(mockDevices.map((d) => ({ ...d, installs: d.installs ? [...d.installs] : undefined })));
    case "rename_device": {
      const id = args.id as string;
      const name = String(args.name ?? "").trim();
      if (!name) throw new Error(L("设备名称不能为空", "Device name can't be empty"));
      const d = mockDevices.find((x) => x.id === id);
      if (d) d.name = name;
      return delay(undefined);
    }
    case "delete_device": {
      const id = args.id as string;
      const idx = mockDevices.findIndex((x) => x.id === id);
      if (idx >= 0 && id !== "d-mock") mockDevices.splice(idx, 1);
      return delay(undefined);
    }
    case "nx_status":
    case "nx_set_enabled":
    case "nx_start_pairing":
    case "nx_cancel_pairing":
    case "nx_remove_device":
    case "nx_rename_device":
    case "nx_set_user":
    case "nx_set_direct":
    case "nx_run_inbox": {
      if (cmd === "nx_set_enabled") mockNx.enabled = args.enabled as boolean;
      if (cmd === "nx_set_direct")
        mockNx.devices.forEach((d) => {
          if (d.id === args.id) Object.assign(d, { direct: args.on as boolean, google: args.on as boolean });
        });
      if (cmd === "nx_run_inbox") {
        const waiting = mockNx.devices.reduce((n, d) => n + d.waiting, 0);
        const say = (detail: object) => window.dispatchEvent(new CustomEvent(mockEventName("nx-inbox"), { detail }));
        say({ device: "Switch", waiting, taking: true, taken: 0, refused: 0, error: null });
        await delay(undefined, 1200);
        mockNx.devices.forEach((d) => {
          if (d.direct || d.waiting) d.inbox = { at: new Date().toISOString(), taken: d.waiting, refused: 0, exported: 2 };
          d.waiting = 0;
        });
        say({ device: "Switch", waiting: 0, taking: false, taken: waiting, refused: 0, error: null });
      }
      if (cmd === "nx_start_pairing") mockNx.pairingCode = "482915";
      if (cmd === "nx_cancel_pairing") mockNx.pairingCode = null;
      if (cmd === "nx_remove_device") mockNx.devices = [];
      if (cmd === "nx_rename_device") mockNx.devices.forEach((d) => d.id === args.id && (d.name = args.name as string));
      if (cmd === "nx_set_user")
        mockNx.devices.forEach((d) =>
          d.users.forEach((u) => {
            if (d.id === args.id && u.uid === args.uid) Object.assign(u, { sync: args.sync as boolean, separate: args.separate as boolean });
          }),
        );
      return delay<NxStatus>({ ...mockNx, running: mockNx.enabled });
    }
    case "launch_mode": {
      // Browser preview: `?handheld` opens the handheld view, `?prompt` a launch question
      // (`?prompt=newer`: another version has newer progress, as the wrapper asks it;
      // `?prompt=apart`, `none`, `anew`, `unsure`, `older`: a conflict as in `mockConflicts`).
      const q = new URLSearchParams(location.search);
      // Scenes for the docs screenshots: the questions as windows on the desktop, the handheld game screen.
      if (mockScene.startsWith("prompt-")) {
        q.set("prompt", mockScene.replace(/^prompt-(conflict-)?/, ""));
        q.set("window", "");
      }
      if (mockScene === "handheld-game" || mockScene === "handheld-unplaced" || mockScene.startsWith("handheld-conflict") || updateScene) q.set("handheld", "");
      const dialog = q.has("window");
      if (q.get("prompt") === "newer")
        return delay<LaunchInfo>({
          mode: "prompt",
          prompt: {
            title: L("Ludonimbus · 《Celeste》在 GOG 版有更新的进度", "Ludonimbus · Celeste has newer progress in the GOG version"),
            text: L(
              "GOG 版 · LAPTOP · 今天 21:14 · 多玩了 1 小时\nPC 版（这里）· DESKTOP-MAIN · 今天 20:44",
              "GOG version · LAPTOP · today 21:14 · 1 h more play\nPC version (here) · DESKTOP-MAIN · today 20:44",
            ),
            level: "info",
            buttons: [
              { id: "take", label: L("用 GOG 版的进度", "Use the GOG version's progress"), key: "a", detail: L("这里现在的存档会先保留，可以撤销", "The saves here are kept first; you can undo it") },
              { id: "join", label: L("用它，以后一直同步", "Use it, keep in sync"), key: "x" },
              { id: "keep", label: L("继续用 PC 版的", "Keep the PC version's"), key: "b" },
            ],
            compare: {
              there: { name: L("GOG 版", "GOG version"), platform: "pc", device: "LAPTOP", at: ago(20), playtime: 13.5 * 3600, size: 6480, files: 3, newer: true },
              here: { name: L("PC 版", "PC version"), platform: "pc", device: "DESKTOP-MAIN", at: ago(50), playtime: 12.5 * 3600, size: 6210, files: 3, newer: false },
              // The same files in other folders.
              convert: "",
              notes: [],
              byPlace: false,
              conflict: false,
            },
            dialog,
          },
          platforms: platformMarks,
          installed: false,
          updated: null,
        });
      if (q.has("prompt")) {
        // As the launch wrapper asks it (`ask_which`): what it says of the two, and with none here the cloud's as an offer.
        const kind = q.get("prompt") ?? "";
        const none = kind === "none";
        const both = !(kind in mockConflicts);
        const title = none
          ? L("本机没有存档", "No saves on this PC")
          : both
            ? L("存档冲突", "Save conflict")
            : kind === "apart"
              ? L("云端有几份不同的进度", "Different saves in the cloud")
              : L("两边的存档不一样", "The saves differ");
        const differ = none
          ? L("本机没有「Bloodborne」的存档，云端有。", "This PC has no saves of \"Bloodborne\"; the cloud does.")
          : both
            ? L("「Bloodborne」的存档在本机和云端都有新的改动。", "Both this PC and the cloud have new changes to the saves of \"Bloodborne\".")
            : kind === "apart"
              ? L("「Bloodborne」在云端有几份不同的进度，本机没有新的进度。", "The cloud has several saves of \"Bloodborne\" that differ, and there is no new progress on this PC.")
              : L("「Bloodborne」的存档在本机和云端不一样。", "The saves of \"Bloodborne\" on this PC and in the cloud differ.");
        const notes: Record<string, string> = {
          both: L(
            "云端那份如果是拷过去、或由 Steam 带过去接着玩的，里面已经有这台设备的进度。",
            "If the cloud's went on from a copy of these, or from what Steam brought over, this device's progress is in it already.",
          ),
          none: L(
            "云端有几份不同的进度，这是其中一份，选了以后会接着问其他的。",
            "The cloud has several saves that differ. This is one of them; once you pick it, you are asked about the others.",
          ),
          anew: L("这台的存档没了以后，又从头玩过。", "The saves on this device were gone, and the game has been played from the beginning since."),
          unsure: L("看不出一份是不是接着另一份玩的。", "Nobody can tell whether one of these went on from the other."),
          older: L(
            "「GPD-Win-Mini」用旧版本的 Ludonimbus 存过存档，看不出云端这份是不是接着这台设备的进度玩的。「GPD-Win-Mini」还没更新的话，请更新。",
            "GPD-Win-Mini made saves with an older Ludonimbus, so nobody can tell whether the cloud's went on from this device's progress. Update Ludonimbus on GPD-Win-Mini if you haven't yet.",
          ),
        };
        return delay<LaunchInfo>({
          mode: "prompt",
          prompt: {
            title: `Ludonimbus · ${title}`,
            text: `${differ}\n\n${
              none
                ? L("请选择这次怎样开始。", "Choose how to start this time.")
                : L(
                    "云端：GPD-Win-Mini 于 2026-11-24 21:30 保存（16 个文件，14.6 MB）\n本机：16 个文件，14.6 MB\n\n请选择这次要使用哪一份。没选的那份也会留在「存档」里，随时可以设回去。",
                    "Cloud: saved by GPD-Win-Mini at 2026-11-24 21:30 (16 files, 14.6 MB)\nThis PC: 16 files, 14.6 MB\n\nChoose which one to use this time. The other one stays under Saves and can be made current again at any time.",
                  )
            }`,
            level: none ? "info" : "warn",
            buttons: [
              {
                id: "cloud",
                label: L("使用云端存档", "Use cloud saves"),
                key: "a",
                detail: none ? L("云端这份会写到本机", "The cloud's saves are written to this PC") : L("本机现在的存档会先保留，可以撤销", "This PC's saves are kept first; you can undo it"),
              },
              {
                id: "local",
                label: none ? L("不用存档，直接玩", "Play without saves") : L("使用本机存档", "Use this PC's saves"),
                key: "x",
                detail: L("云端那份留在「存档」里，可以再设为当前", "The cloud's stays under Saves; you can make it current again"),
              },
              { id: "cancel", label: L("暂不启动", "Don't start"), key: "b" },
            ],
            // The same facts on both, the one written later marked by its badge only.
            compare: {
              there: { name: L("云端", "Cloud"), platform: "emu:shadps4", device: "GPD-Win-Mini", at: ago(300), playtime: 40 * 3600, size: 15309618, files: 16, newer: false },
              here: none
                ? null
                : { name: L("本机", "This PC"), platform: "emu:shadps4", device: "DESKTOP-MAIN", at: ago(40), playtime: 40.5 * 3600, size: 15309618, files: 16, newer: true },
              convert: "",
              notes: both ? [notes.both] : [notes[kind]].filter(Boolean),
              byPlace: true,
              conflict: !none,
            },
            dialog,
          },
          platforms: platformMarks,
          installed: false,
          updated: null,
        });
      }
      // `?installed`: the AppImage just installed itself (Linux); `?updated`: an update was installed in the app.
      return delay<LaunchInfo>({
        mode: q.has("handheld") ? "handheld" : "desktop",
        prompt: null,
        platforms: {},
        installed: q.has("installed"),
        updated: q.has("updated") ? "1.1.1" : null,
      });
    }
    case "prompt_answer":
      console.info("prompt answer:", args.choice);
      return delay(undefined);
    case "prompt_shown":
    case "set_fullscreen":
    case "quit_handheld":
    case "handheld_zoom":
      return delay(undefined);
    case "nx_inbox_news":
      return delay(mockScene === "library-switch-inbox" ? { device: "Switch", waiting: 2, taking: false, taken: 0, refused: 0, error: null } : null);
    case "pads_start":
      return delay(false);
    case "steam_rename":
      return delay(true);
    case "playtime_detail":
    case "playtime_exclude":
    case "playtime_link": {
      if (cmd === "playtime_exclude") {
        const out = mockPlaytimeOut(key);
        if (args.on) out.add(args.id as string);
        else out.delete(args.id as string);
      }
      if (cmd === "playtime_link") {
        const links = mockPlaytimeLinks(key);
        const at = links.findIndex((l) => l.source === args.source && l.title === args.title);
        if (at >= 0) links.splice(at, 1);
        if (args.on) links.push({ source: args.source as string, title: args.title as string });
      }
      return delay(mockPlaytimeDetail(key), cmd === "playtime_detail" ? 250 : 400);
    }
    case "playtime_sources":
      return delay([
        { source: "steam", name: "Steam" },
        { source: "xbox", name: "Xbox" },
      ]);
    case "playtime_candidates":
      return delay(
        args.source === "steam"
          ? [
              { source: "steam", title: "1145360", name: "Hades", secs: 61200 },
              { source: "steam", title: "3000000001", name: "Celeste (Mods)", secs: 5400 },
              { source: "steam", title: "413150", name: null, secs: 900 },
            ].filter((c) => !mockPlaytimeLinks(key).some((l) => l.title === c.title))
          : [{ source: "xbox", title: "1717113201", name: "Celeste", secs: 7200 }].filter((c) => !mockPlaytimeLinks(key).some((l) => l.title === c.title)),
      );
    case "dismiss_newer":
      newerDismissed.add(String(args.id));
      return delay(undefined);
    case "handheld_info": {
      // A handheld only where the docs screenshots show one (the library's line about it: ?scene=library-handheld);
      // the big screen's guide on a Steam Deck that has Decky Loader and isn't in Steam yet (?scene=handheld-guide).
      // DroidDeck with its Decky Loader (?scene=settings-droiddeck), or without it (?scene=settings-droiddeck-noloader).
      const deck = mockScene === "handheld-guide" || !!updateScene;
      const droid = mockScene.startsWith("settings-droiddeck") || new URLSearchParams(location.search).has("droiddeck");
      const droidLoader = mockScene !== "settings-droiddeck-noloader";
      // `?linux`: a Steam Deck in desktop mode (Decky Loader there, the background service off).
      const linux = mockScene === "settings-linux" || deck || new URLSearchParams(location.search).has("linux");
      // `?plugin`: an older plugin is in Decky.
      const older = !!updateScene || new URLSearchParams(location.search).has("plugin");
      const plugin = { installed: older ? mockPlugin : null, bundled: mockBundled, current: older && mockPlugin === mockBundled };
      return delay<HandheldInfo>({
        device: deck ? "Steam Deck OLED" : droid ? "DroidDeck" : !mockScene || mockScene.includes("handheld") ? "ROG Ally" : null,
        steamGamepadUi: false,
        mode: mockHandheldMode,
        inSteam: null,
        xboxFse: false,
        // Linux only: ?scene=settings-linux, ?scene=settings-droiddeck.
        decky: droid
          ? { loader: droidLoader, ...plugin, terminal: false, direct: droidLoader, api: droidLoader, droiddeck: true }
          : linux
            ? { loader: true, ...plugin, terminal: true, direct: false, api: true, droiddeck: false }
            : null,
        // DroidDeck has no systemd.
        service: { systemd: linux, installed: false, running: false },
      });
    }
    case "set_handheld_mode":
      mockHandheldMode = args.mode as HandheldMode;
      return delay(undefined);
    case "decky_install":
      mockPlugin = mockBundled;
      return delay<DeckyInstalled>({ how: mockScene.startsWith("settings-droiddeck") || new URLSearchParams(location.search).has("droiddeck") ? "direct" : "loader", lingering: null }, 900);
    case "decky_save_zip":
      return delay("/home/deck/Downloads/Ludonimbus-decky.zip");
    case "service_install":
      return delay(true);
    case "report_draft": {
      // What core report::draft writes; ?scene=report-relay: a build with the relay.
      const kind = args.kind as ReportKind;
      const g = args.key ? overview.games.find((x) => x.key === args.key) : undefined;
      const what = { misdetected: "Recognised wrongly / 识别有误", missingRule: "No conversion rule / 缺少转换规则", unconvertible: "Conversion didn't work / 转换不能用", saveNotFound: "Saves not found / 存档找不到", feedback: "Feedback / 反馈" }[kind];
      const saves = g ? [{ name: "<winLocalAppData>/" + g.name + "/save1.sav", size: 48_213 }, { name: "<winLocalAppData>/" + g.name + "/settings.ini", size: 912 }] : [];
      const game = g ? ["", "### Game / 游戏", "", "- name: " + g.name, "- kind: pc", "- ids: name:" + g.name.toLowerCase(), "- saves found: " + saves.length, ...saves.map((s) => "  - " + s.name + " (" + s.size + " B)")] : [];
      const body = ["### What / 什么问题", "", what, ...(args.note ? ["", String(args.note)] : []), ...game, "", "### Environment / 环境", "", "- Ludonimbus 1.0.0", "- windows x86_64", "- cloud: webdav", "", "### Log / 日志", "", "```text", "sync.log: [sync] ~/Saves checked, nothing changed", "```", ""].join("\n");
      return delay<ReportDraft>({ kind, title: g ? what + ": " + g.name : what, body, saves, canSend: mockScene === "report-relay" });
    }
    case "report_send":
      return delay("https://github.com/Shupian0510/Ludonimbus/issues/1", 900);
    case "report_issue_page":
      return delay("https://github.com/Shupian0510/Ludonimbus/issues/new?template=bug.yml");
    case "steam_add_ludonimbus":
      return delay(3123456789, 600);
    case "newer_version":
      return delay<NewerVersion | null>(
        key === "celeste"
          ? { key: "celeste-gog", name: "Celeste", label: "GOG", snapshot: snap("01NEWER", 90, "LAPTOP", "auto-exit", 30_000, 3) }
          : null,
        300,
      );
    case "collection_stats":
      return delay<CollectionStats>({ achievementsUnlocked: 87, achievementsTotal: 142 }, 100);
    case "refresh_cloud_library": {
      if (guideScene) {
        const cloudOnly = secondDeviceScene ? guideCloud.filter((c) => !guideGames.some((g) => g.key === c.key)) : [];
        return delay<CloudLibrary>({ cloudOnly, families: {}, fetchedAt: ago(0), error: null }, 400);
      }
      const families: Record<string, string> = {};
      for (const g of overview.games) families[g.key] = g.family;
      for (const c of overview.cloudOnly) families[c.key] = c.family;
      return delay<CloudLibrary>({ cloudOnly: overview.cloudOnly, families, fetchedAt: ago(0), error: null }, 300);
    }
    case "cloud_game_info":
      return delay<CloudGameInfo>(
        {
          playtime: overview.cloudOnly.find((c) => c.key === key)?.playtime ?? devicePlaytime(0, 0, 0),
          gameBackup: key === "hollow-knight" ? { versions: 2, size: 9.1e9, createdAt: ago(60 * 26), deviceName: "GPD-Win-Mini" } : null,
        },
        300,
      );
    case "other_installs":
      return delay(mockInstalls((args.key as string | null) ?? null), 200);
    case "newest_to_convert": {
      const all = historyOf(key).filter((s) => !s.incomplete);
      return delay(all.find((s) => s.id === headOf(key)) ?? all[0] ?? null);
    }
    case "player_saves":
      return delay(mockPlayers(), 300);
    case "add_install":
      return delay(mockAddInstall(args.id as string), 400);
    case "remove_game": {
      const i = overview.games.findIndex((g) => g.key === key);
      if (i >= 0) overview.games.splice(i, 1);
      const a = steamCloudApps.findIndex((x) => x.key === key);
      // The extra Steam version (see `mockInstalls`) is listed from there again.
      if (a >= 0 && key.startsWith("steam-")) steamCloudApps.splice(a, 1);
      else if (a >= 0) Object.assign(steamCloudApps[a], { key: null, state: "steam" });
      return delay(undefined);
    }
    case "link_games": {
      const keys = args.keys as string[];
      const all = [...overview.games, ...overview.cloudOnly];
      const fam = all.find((g) => g.key === keys[1])?.family ?? keys[0];
      for (const g of all) if (keys.includes(g.key)) Object.assign(g, { family: fam, link: `link:${fam}` });
      return delay(undefined);
    }
    case "unlink_game": {
      const g = [...overview.games, ...overview.cloudOnly].find((x) => x.key === key);
      if (g) Object.assign(g, { family: key, link: `solo:${key}` });
      return delay(undefined);
    }
    case "migration_plan": {
      const req = args.request as MigrationRequest;
      if (req.targetInstall) return delay<TransferPlan>(mockOutsidePlan(req), 500);
      const plan = mockMigration(req);
      const target = overview.games.find((g) => g.key === req.target);
      const store = target ? mockStore(target) : null;
      plan.steamCloud = !!store && store.mode !== "managed";
      return delay<TransferPlan>(plan, 500);
    }
    case "migration_blockers": {
      xboxAppChecks += 1;
      const breq = args.request as MigrationRequest;
      const plan = breq.targetInstall ? mockOutsidePlan(breq) : mockMigration(breq);
      return delay<MigrationBlocker[]>(plan.blockers.filter((b) => b.kind === "xboxApp" || b.kind === "running" || b.kind === "syncing"), 150);
    }
    case "migration_run": {
      const req = args.request as MigrationRequest;
      // Into a game outside the library: what it had is kept on this PC.
      if (req.targetInstall) {
        const p = mockOutsidePlan(req);
        const id = `01KEPT${mockKept.length}`;
        mockKept.unshift({ id, name: mockInstalls(null).find((i) => i.id === req.targetInstall)?.name ?? "", from: p.source.name, at: new Date().toISOString(), undone: false });
        return delay<MigrationReport>({ outcome: null, moved: p.items, left: p.left, failed: null, undo: false, kept: id }, 900);
      }
      const plan = mockMigration(req);
      if (plan.blockers.length) {
        return delay<MigrationReport>({ outcome: null, moved: [], left: plan.left, failed: { reason: plan.blockers.map((b) => b.kind).join(", "), file: null, unchanged: true }, undo: false, kept: null }, 400);
      }
      const t = overview.games.find((g) => g.key === req.target);
      if (t) t.replaced = { at: new Date().toISOString(), device: plan.source.device };
      if (plan.conversion) byHand.add(req.target);
      // What was here can be taken back (`undo_replace`).
      const back = syncedId[req.target] ?? headOf(req.target);
      if (back) undoTo[req.target] = back;
      return delay<MigrationReport>({ outcome: { kind: "uploaded", id: "01APPLIED" }, moved: plan.items, left: plan.left, failed: null, undo: !!back, kept: null }, 900);
    }
    case "kept_conversions":
      return delay<KeptConversion[]>(mockKept.map((k) => ({ ...k })), 150);
    case "undo_conversion": {
      const k = mockKept.find((x) => x.id === args.id);
      if (k) k.undone = true;
      return delay(k?.name ?? "", 400);
    }
    case "game_backup_request_install":
      return delay(undefined);
    case "add_from_cloud": {
      const c = guideCloud.find((x) => x.key === key);
      if (guideScene) return delay(guideAdd(key, c?.name ?? key, 0, 0), 300);
      // 「从云端恢复」 on a grey card: it is a game of this PC now, and the cloud's saves wait to be written here.
      const at = overview.cloudOnly.findIndex((x) => x.key === key);
      if (at >= 0) {
        const [co] = overview.cloudOnly.splice(at, 1);
        snapshots[key] = [snap(`01${key.slice(0, 4).toUpperCase()}`, 60 * 20, "LAPTOP", "auto-exit", 2.1e6, 4)];
        checks[key] = report(key, "canRestore", 0, 0);
        const exe = typeof args.exe === "string" ? args.exe : "";
        overview.games.push(game(key, co.name, 0, "", exe, ["{ludusavi}"], { adapter: null, adapterName: null, platform: null, ludusaviTitle: co.name, steam: null, family: co.family, source: co.source, playtime: co.playtime, exeExists: !!exe, playable: !!exe }));
      }
      return delay(key, 300);
    }
    case "import_games": {
      // Like the app: all of them are added first, then their saves come a few at a time, each telling how far it is.
      const items = args.items as ImportItem[];
      const say = (p: ImportProgress) => window.dispatchEvent(new CustomEvent(mockEventName("import-progress"), { detail: p }));
      const ends: ImportProgress[] = [];
      // Docs screenshots stop in the middle.
      const still = mockScene === "library-importing";
      for (const i of items) {
        const size = 4e5 + (i.key.length % 5) * 9e5;
        if (guideScene) guideAdd(i.key, guideCloud.find((x) => x.key === i.key)?.name ?? i.key, 0, 0);
        else {
          const at = overview.cloudOnly.findIndex((x) => x.key === i.key);
          const co = overview.cloudOnly[at];
          if (co && !still) {
            overview.cloudOnly.splice(at, 1);
            checks[i.key] = report(i.key, "synced", 3, size);
            snapshots[i.key] = [snap(`01${i.key.slice(0, 4).toUpperCase()}`, 60 * 20, "LAPTOP", "auto-exit", size, 3)];
            const exe = i.exe ?? i.found?.exe ?? (i.found?.storeAppid != null ? `D:\\SteamLibrary\\steamapps\\common\\${co.name}\\game.exe` : "");
            overview.games.push(game(i.key, co.name, 0, "", exe, ["{ludusavi}"], { adapter: co.adapter, adapterName: co.adapterName, platform: co.platform, ludusaviTitle: co.name, steam: null, family: co.family, source: co.source, playtime: co.playtime, exeExists: !!exe, playable: !!exe }));
          }
        }
        say({ key: i.key, added: i.key, step: { kind: "waiting" } });
      }
      const one = async (i: ImportItem, n: number) => {
        const at = (step: ImportProgress["step"]) => say({ key: i.key, added: i.key, step });
        at({ kind: "checking" });
        await delay(undefined, 500 + n * 120);
        const total = 4e5 + (i.key.length % 5) * 9e5;
        for (let k = 1; k <= 4; k++) {
          at({ kind: "downloading", done: (total * k) / 4, total });
          if (still && n === 1) return new Promise<void>(() => undefined);
          await delay(undefined, 260);
        }
        at({ kind: "applying" });
        await delay(undefined, 200);
        // One of them has progress of its own here, one isn't reached.
        const step: ImportProgress["step"] =
          n === 2 && items.length > 3
            ? { kind: "compare" }
            : n === 3 && items.length > 4
              ? { kind: "failed", message: L("云端暂时无法访问：Google 服务器错误 500", "The cloud can't be reached right now: Google server error 500") }
              : { kind: "taken" };
        if (step.kind === "compare") checks[i.key] = report(i.key, "conflict", 3, total);
        ends.push({ key: i.key, added: i.key, step });
        at(step);
      };
      const queue = items.map((i, n) => [i, n] as const);
      await Promise.all(
        Array.from({ length: 3 }, async () => {
          for (let next = queue.shift(); next; next = queue.shift()) await one(next[0], next[1]);
        }),
      );
      return items.map((i) => ends.find((e) => e.key === i.key)!);
    }
    case "cloud_games":
      return delay<CloudGame[]>([{ key: "hollow-knight", name: "Hollow Knight", adapter: null, saves: [], exclude: [], waitFor: [], roots: {}, ludusaviTitle: "Hollow Knight" }]);
    case "ludusavi_search":
      return delay(["Hollow Knight", "Hollow Knight: Silksong"]);
    case "update_rules":
      return delay({ version: 1764720000, updated: true }, 700);
    case "check_update": {
      const none: UpdateInfo = { current: "1.1.0", available: false, version: null, notes: null, date: null, byHand: null };
      // The docs' pictures have none, but for the big screen's question about one (Updates.tsx).
      if ((mockScene && !updateScene) || updateScene === "-plugin" || new URLSearchParams(location.search).has("updated")) return delay(none);
      return delay<UpdateInfo>(
        {
          ...none,
          available: true,
          version: "1.1.1",
          notes: mockNotes,
          date: new Date().toISOString(),
          byHand:
            updateScene === "-flatpak"
              ? L("Flatpak 版不能在应用里更新：下载新的 Ludonimbus.flatpak，用 flatpak install 覆盖安装", "The Flatpak can't update itself: download the new Ludonimbus.flatpak and install it over this one with flatpak install")
              : null,
        },
        600,
      );
    }
    case "install_update":
      // As far as the app goes in a browser: it downloads, and says why it stops there.
      for (let n = 0; n <= 20; n++) {
        window.dispatchEvent(new CustomEvent(mockEventName("update-progress"), { detail: { downloaded: (112_600_000 * n) / 20, total: 112_600_000 } }));
        await delay(undefined, 180);
      }
      await delay(undefined, 1200);
      throw new Error(L("浏览器里的预览到这里为止", "The preview in a browser goes no further"));
    case "steam_plugin_status":
      return delay<SteamPluginStatus>({
        steamRoot: "C:\Program Files (x86)\Steam",
        steamRunning: true,
        bundled: true,
        millennium: steamPluginOn ? "installed" : "missing",
        pluginInstalled: steamPluginOn,
        pluginEnabled: steamPluginOn,
        pluginCurrent: steamPluginOn,
      });
    case "steam_plugin_install":
      steamPluginOn = true;
      return delay<SteamPluginInstall>({ millenniumInstalled: "v3.6.3", steamRestarted: true }, 1500);
    case "steam_plugin_remove":
      steamPluginOn = false;
      return delay(undefined, 800);
    case "scan_quick":
      // Like the app's scan, a game the save library has says so (the docs' scenes show every game as new).
      return delay(
        quickScan.map(byEmulator).map((f) => {
          const k = mockScene ? undefined : inLibrary[f.id];
          return k && overview.games.some((g) => g.key === k) ? { ...f, addedKey: k } : f;
        }),
        500,
      );
    case "scan_ludusavi":
      // Quicker in the guide's scenes, which go through several steps for their screenshot.
      return delay(ludusaviScan, guideScene ? 600 : 2500);
    case "scan_folder":
      return delay(deckFolder(args.path as string) ?? folderScan, 600);
    case "program_found":
      return delay(deckFolder((args.path as string).replace(/[/][^/]*$/, ""))?.[0] ?? folderScan[1], 300);
    case "game_folders":
      return delay<GameFolder[]>([
        { label: "Steam C:", path: "C:\\Program Files (x86)\\Steam\\steamapps\\common" },
        { label: "Steam D:", path: "D:\\SteamLibrary\\steamapps\\common" },
        { label: "Xbox", path: "C:\\XboxGames" },
        { label: "Epic", path: "C:\\Program Files\\Epic Games" },
      ]);
    case "pick_exe":
      return delay(`${(args.start as string | null) ?? "C:\\Games"}\\Starfield\\Starfield.exe`);
    case "pick_folder":
      // An emulator's folder: a portable Eden this library doesn't know yet.
      return delay(/模拟器|emulator/i.test((args.title as string | null) ?? "") ? "D:\\Emulators\\Eden" : "D:\\Games");
    case "steam_find_roots":
      return delay(["C:\\Program Files (x86)\\Steam", "D:\\Steam"], 400);
    case "steam_set_root":
      return delay((args.path as string | null) ?? "C:\\Program Files (x86)\\Steam");
    case "cloud_folder_suggestions":
      return delay<SyncFolder[]>(
        [
          { label: "OneDrive", path: "C:\\Users\\me\\OneDrive\\Ludonimbus", existing: false },
          { label: "Google Drive", path: "G:\\My Drive\\Ludonimbus", existing: true },
        ],
        400,
      );
    case "add_found":
      if (guideScene) {
        const f = args.found as Found;
        return delay(guideAdd((args.name as string).toLowerCase().replace(/[^a-z0-9]+/g, "-"), args.name as string, f.saveFiles, f.saveBytes), 300);
      }
      {
        // 「管理」: it is a game of this PC now, with saves the cloud doesn't have yet.
        const f = args.found as Found;
        const name = args.name as string;
        const k = f.addedKey ?? name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
        // The next scan says it is in the library (see `scan_quick`).
        if (quickScan.some((q) => q.id === f.id)) inLibrary[f.id] = k;
        if (!overview.games.some((g) => g.key === k)) {
          checks[k] = report(k, "notUploaded", f.saveFiles || 3, f.saveBytes || 12000);
          overview.games.push(
            game(k, name, 0, "", f.exe ?? "", f.saves.length ? f.saves : ["{ludusavi}"], {
              // The platform that installed it (the Games page's categories and tags).
              installedBy: f.platform && f.platform !== "steam" && !f.notInstalled ? f.platform : null,
              adapter: f.adapter,
              adapterName: f.adapterName,
              platform: null,
              ludusaviTitle: f.ludusaviTitle,
              // Found as a Steam shortcut: it is in Steam already.
              steam: f.steamAppid != null ? { account: f.steamAccount ?? "12345678", appid: f.steamAppid, enabled: true, created: false, name: f.name, wanted: f.name } : null,
              health: { state: f.steamAppid != null ? "ok" : "notLinked" },
              art: { cover: null, wide: null, hero: null, logo: null, icon: null },
              source: { kind: f.emulator ? "emulator" : f.platform === "xbox" ? "xbox" : "pc", name: f.emulator ?? null, detail: null, label: null, logo: null },
              exeExists: !!f.exe,
              playable: !!f.exe,
              lastSyncAt: null,
              lastSyncedDevice: null,
            }),
          );
        }
        return delay(k, 300);
      }
    case "detect_adapter": {
      const exe = (args.exe as string).toLowerCase();
      if (exe.endsWith("dolphin.exe")) return delay<AdapterInfo>({ key: "dolphin", name: "Dolphin", label: L("Dolphin（整个模拟器的存档）", "Dolphin (whole emulator)"), emulator: true });
      if (exe.endsWith("ryujinx.exe")) return delay<AdapterInfo>({ key: "ryujinx", name: "Ryujinx", label: L("Ryujinx（整个模拟器的存档）", "Ryujinx (whole emulator)"), emulator: true });
      if (exe.endsWith("soh.exe")) return delay<AdapterInfo>({ key: "soh", name: L("塞尔达传说：时之笛", "The Legend of Zelda: Ocarina of Time"), label: L("塞尔达传说：时之笛", "The Legend of Zelda: Ocarina of Time"), emulator: false });
      return delay(null);
    }
    case "savefind_suggest":
      return delay<SaveCandidate[]>([
        {
          path: "C:\\Users\\me\\AppData\\LocalLow\\Indie Studio\\Some Indie",
          pattern: "{home}/AppData/LocalLow/Indie Studio/Some Indie/**",
          files: 3,
          bytes: 48213,
          modified: ago(60 * 20),
          sample: ["save0.dat", "settings.json"],
          reason: L("Unity 游戏的存档位置（Indie Studio / Some Indie）", "where Unity games keep saves (Indie Studio / Some Indie)"),
          likely: true,
        },
        {
          path: "D:\\Games\\Some Indie\\saves",
          pattern: "{install}/saves/**",
          files: 2,
          bytes: 20480,
          modified: ago(60 * 24 * 3),
          sample: ["slot1.sav"],
          reason: L("游戏目录里的存档文件夹", "save folder in the game folder"),
          likely: false,
        },
        {
          path: "C:\\Users\\me\\Documents\\My Games\\Some Indie",
          pattern: "{documents}/My Games/Some Indie/**",
          files: 1,
          bytes: 2048,
          modified: ago(60 * 24 * 40),
          sample: ["settings.ini"],
          reason: L("名字和游戏相近（C:\\Users\\me\\Documents\\My Games）", "similar name (C:\\Users\\me\\Documents\\My Games)"),
          likely: false,
        },
      ]);
    case "savefind_titles":
      return delay<SaveTitle[]>(
        (args.name as string).trim()
          ? [
              { title: "Some Indie", likely: true, reason: L("名字相同", "same name"), files: 3 },
              { title: "Some Indie 2", likely: false, reason: L("名字相近", "similar name"), files: 0 },
            ]
          : [],
        700,
      );
    case "exe_in_folder":
      return delay(`${args.path as string}\\Some Indie.exe`);
    case "add_custom":
      return delay(((args.name as string) || (args.ludusaviTitle as string) || "game").toLowerCase().replace(/[^a-z0-9]+/g, "-"), 300);
    case "savefind_watch_start":
      return delay(undefined);
    case "savefind_watch_stop":
      return delay<SaveCandidate[]>(
        [{ path: "C:\\Users\\me\\Saved Games\\Some Indie", pattern: "{home}/Saved Games/Some Indie/**", files: 1, bytes: 9120, modified: ago(1), sample: ["slot1.sav"], reason: L("刚才被写入", "just written"), likely: false }],
        600,
      );
    case "folder_to_pattern":
      return delay(args.path as string);
    // The folders the saves are in (SavePlaces.tsx); one picked takes the place of another, until the page is reloaded.
    case "save_folders": {
      const g = overview.games.find((x) => x.key === key);
      const emulated = g?.source.kind === "emulator";
      const c = checks[key];
      const gone = mockScene === "game-detail-missing";
      const first = `C:\\Users\\me\\${emulated ? "AppData\\Roaming\\Ryujinx\\bis\\user\\save\\0000000000000003" : `AppData\\LocalLow\\${g?.name ?? key}\\Saves`}`;
      const folders = mockPlaces[key] ?? (mockUnplaced && key === "celeste" ? [] : [first, ...(gone ? ["E:\\Games\\Saves"] : [])]);
      return delay<SaveFolders>(
        {
          folders: folders.map((path, i) => ({ path, exists: !(gone && i === 1), files: i === 0 ? (c?.localFiles ?? 0) : 0, size: i === 0 ? (c?.localSize ?? 0) : 0 })),
          fixedBy: emulated ? "emulator" : null,
          canReset: !!mockPlaces[key],
        },
        300,
      );
    }
    case "change_save_folder": {
      const from = args.from as string | null;
      const now = mockPlaces[key] ?? (from ? [from] : []);
      if (from === args.folder) return delay(null);
      mockPlaces[key] = from ? now.map((p) => (p === from ? (args.folder as string) : p)) : [...now, args.folder as string];
      return delay<PlacesBefore>({ saves: [], exclude: [], foldersHere: [] });
    }
    case "reset_save_folders":
    case "put_back_save_folders":
      delete mockPlaces[key];
      return delay<PlacesBefore>({ saves: [], exclude: [], foldersHere: [] });
    case "place_saves_here":
      mockUnplaced = null;
      return delay(undefined);
    case "sgdb_status":
      return delay<SgdbStatus>({ hasKey: !["settings-sgdb", "guide-art"].includes(mockScene), keyPage: "https://www.steamgriddb.com/profile/preferences/api" });
    case "sgdb_set_key":
    case "sgdb_clear_key":
      return delay(undefined);
    case "sgdb_search":
      return delay<SgdbGame[]>([
        { id: 1, name: args.term as string, year: 2018, verified: true },
        { id: 2, name: `${args.term as string}: Farewell`, year: 2019, verified: false },
      ]);
    case "sgdb_images": {
      const pool = sgdbPool(args.kind);
      return delay<SgdbImage[]>(pool.map((u, i) => ({ id: i + 10, url: u, thumb: u, width: 600, height: 900, score: [12, 31, 4][i] ?? 0, style: "alternate", author: "someone" })), 400);
    }
    case "art_choices": {
      const g = overview.games.find((x) => x.key === args.key);
      const own = mockArtChoices[args.key as string] ?? {};
      const kinds = ["cover", "wide", "hero", "logo", "icon"] as const;
      return delay<ArtChoice[]>(kinds.map((k) => own[k] ?? { kind: k, by: g?.art[k] ? "auto" : null, at: null, device: "", source: null }), 120);
    }
    case "set_shelf": {
      const keys = new Set(args.keys as string[]);
      const tag = args.tag as string;
      for (const v of [...overview.games, ...(overview.cloudOnly ?? [])]) {
        if (!keys.has(v.key)) continue;
        // A card has one place in the order (shelf.rs).
        const now = (v.shelves ?? []).filter((x) => x !== tag && !(tag.startsWith("ord:") && x.startsWith("ord:")));
        v.shelves = args.on ? [...now, tag] : now;
      }
      // A collection stays when its last game is taken out (collections.rs).
      if (tag.startsWith("col:") && !args.on) (mockChosen[tag.slice(4)] ??= { steam: true, hidden: false, kept: false }).kept = true;
      return delay(undefined, 350);
    }
    case "collection_show": {
      const id = args.id as string;
      const c = id === "library" ? overview.collections.library : id === "favorite" ? overview.collections.favorite : (mockChosen[id.slice(4)] ??= { steam: true, hidden: false, kept: false });
      if (typeof args.steam === "boolean") c.steam = args.steam;
      if (typeof args.library === "boolean") c.hidden = !args.library;
      return delay(mockCollections(), 700);
    }
    case "collection_create":
      mockChosen[args.name as string] = { steam: true, hidden: false, kept: true };
      return delay(mockCollections(), 700);
    case "collection_rename": {
      const id = args.id as string;
      if (id === "library") overview.collections.library.name = args.name as string;
      else mockRetag(id.slice(4), args.name as string);
      return delay(mockCollections(), 900);
    }
    case "collection_delete":
      mockRetag((args.id as string).slice(4), null);
      return delay(mockCollections(), 900);
    case "collections_in_steam": {
      // `?steam=closed` (restart, update, noPlugin): how the Steam here stands.
      const when = (new URLSearchParams(location.search).get("steam") ?? "ready") as CollectionsWhen;
      const off = mockCollections().list.filter((c) => !c.steam);
      return delay<CollectionsInSteam>({ when, decky: when === "update", left: when === "ready" ? off.map((c) => c.name) : [] }, 100);
    }
    // 「最近删除」 for games only the cloud has (cloudtrash.rs): a `del:` tag moves them out of the library.
    case "delete_cloud_games": {
      const keys = new Set(args.keys as string[]);
      const at = new Date().toISOString();
      for (const v of overview.cloudOnly.filter((c) => keys.has(c.key))) v.shelves = [...(v.shelves ?? []).filter((x) => !x.startsWith("del:")), `del:${at}`];
      overview.deleted = [...overview.deleted, ...overview.cloudOnly.filter((c) => keys.has(c.key))];
      overview.cloudOnly = overview.cloudOnly.filter((c) => !keys.has(c.key));
      return delay(undefined, 400);
    }
    case "restore_cloud_games": {
      const keys = new Set(args.keys as string[]);
      for (const v of overview.deleted.filter((c) => keys.has(c.key))) v.shelves = (v.shelves ?? []).filter((x) => !x.startsWith("del:"));
      overview.cloudOnly = [...overview.cloudOnly, ...overview.deleted.filter((c) => keys.has(c.key))];
      overview.deleted = overview.deleted.filter((c) => !keys.has(c.key));
      return delay(undefined, 400);
    }
    case "purge_cloud_game":
      overview.deleted = overview.deleted.filter((c) => c.key !== key);
      return delay(false, 500);
    case "art_set_url":
    case "art_set_file": {
      // No Steam plugin in the preview: Steam shows it after a restart.
      if (args.steam) mockSteamArt.restorable = [...new Set([...mockSteamArt.restorable, args.kind as string])];
      const kind = args.kind as keyof GameView["art"];
      const url = cmd === "art_set_url" ? (args.url as string) : null;
      (mockArtChoices[args.key as string] ??= {})[kind] = { kind, by: "user", at: new Date().toISOString(), device: "DESKTOP-MAIN", source: url ?? "file" };
      const g = overview.games.find((x) => x.key === args.key);
      if (g && url) g.art[kind] = url;
      if (g && args.game) g.artGame = args.game as GameView["artGame"];
      return delay<SteamArtOutcome>({ live: false, restart: !!args.steam, iconWaits: false }, 500);
    }
    case "art_auto": {
      // Back to SteamGridDB's most popular; Steam's own image goes back.
      const kind = args.kind as keyof GameView["art"];
      const best = sgdbPool(kind)[1];
      (mockArtChoices[args.key as string] ??= {})[kind] = { kind, by: "auto", at: null, device: "DESKTOP-MAIN", source: best };
      const g = overview.games.find((x) => x.key === args.key);
      if (g) g.art[kind] = best;
      mockSteamArt.restorable = mockSteamArt.restorable.filter((k) => k !== kind);
      return delay<SteamArtOutcome>({ live: false, restart: true, iconWaits: false }, 400);
    }
    case "art_steam_state":
      return delay<SteamArtState>({ ...mockSteamArt, restorable: [...mockSteamArt.restorable] }, 150);
    case "art_steam_restore":
      mockSteamArt.restorable = mockSteamArt.restorable.filter((k) => k !== args.kind);
      return delay<SteamArtOutcome>({ live: false, restart: true, iconWaits: false }, 400);
    case "steam_add_games":
      // They are in Steam now, as shortcuts Ludonimbus made.
      for (const k of args.keys as string[]) {
        const g = overview.games.find((x) => x.key === k);
        if (g && !g.steam) Object.assign(g, { steam: { account: (args.account as string | null) ?? "12345678", appid: 3000000001, enabled: true, created: true }, health: { state: "ok" } });
      }
      return delay<SteamAddResult[]>((args.keys as string[]).map((k) => ({ key: k, error: null })), 1200);
    case "steam_cloud_apps":
      return delay(
        steamCloudApps.map((a) => {
          const g = overview.games.find((x) => x.key === a.key);
          // As the backend says it: from the entry's mode and whether it syncs by itself.
          return { ...a, autoSync: a.key ? (g?.autoSync ?? true) : false, state: g ? (mockStore(g)?.mode ?? a.state) : a.state };
        }),
        300,
      );
    case "emulators_here":
      return delay(mockEmulators, 500);
    case "platforms":
      // No logos in the preview: they come from the programs on the PC.
      return delay<PlatformView[]>(
        mockStores.map(([key, name, client]) => ({ key, name, logo: null, client, dirs: mockPlatformDirs[key] ?? [], libraries: client ? (mockLibraries[key] ?? []) : [] })),
        200,
      );
    case "platform_add_dir": {
      const list = (mockPlatformDirs[args.platform as string] ??= []);
      if (!list.includes(args.dir as string)) list.push(args.dir as string);
      return delay(3, 400);
    }
    case "platform_remove_dir":
      mockPlatformDirs[args.platform as string] = (mockPlatformDirs[args.platform as string] ?? []).filter((d) => d !== args.dir);
      return delay(undefined, 200);
    case "platform_find": {
      // The ones on this PC are found again as they are; the others nowhere.
      const client = mockStores.find(([k]) => k === args.platform)?.[2] ?? null;
      return delay<PlatformFind>({ client, games: client ? 1 : 0, added: [] }, 1200);
    }
    case "emulator_games":
      return delay(mockEmulatorGames(args.key as string), 400);
    case "emulator_list":
      return delay(mockEmuViews(), 300);
    case "emulator_probe":
      return delay(mockEmuProbe(args.path as string), 700);
    case "emulator_titles": {
      const e = mockEmuEntries().find((x) => x.id === args.id);
      return delay(e ? mockEmuTitles(e.adapter, e.ignored) : [], 400);
    }
    case "emulator_add": {
      // Kept from now on: each chosen game joins the library like a found emulator game.
      const p = mockEmuProbe(args.exe as string);
      mockEmuGone.delete(p.adapter);
      const added: string[] = [];
      for (const k of args.keys as string[]) {
        const x = p.titles.find((t) => t.key === k);
        const more = (mockEmuMore[p.adapter] ?? []).find((m) => `${m.variant ?? "default"}:${m.id}` === k);
        if (!x) continue;
        if (x.game) {
          added.push(x.game);
          continue;
        }
        const f = found(`emulator:${p.adapter}:${k}`, x.name, "emulator", {
          exe: p.exe,
          args: x.args,
          adapter: p.adapter,
          adapterName: `${p.name}（${x.id}）`,
          saves: more?.saves ?? nxSaves(x.id),
          saveFiles: x.hasSaves ? 3 : 0,
          saveBytes: x.hasSaves ? 4.2e5 : 0,
          addedKey: `${p.adapter}-${x.id.toLowerCase()}`,
        });
        added.push((await mockInvoke("add_found", { found: f, name: x.name })) as string);
      }
      const g = overview.games.find((x) => added.includes(x.key));
      if (g) Object.assign(g, { source: { kind: "emulator", name: p.name, detail: p.platform, label: null, logo: null } });
      return delay<Added>({ entry: p.adapter, games: added, failed: [] }, 600);
    }
    case "emulator_update": {
      const id = args.id as string;
      const patch = args.patch as EntryPatch;
      const ch = (mockEmuChanged[id] ??= {});
      Object.assign(ch, patch);
      if (patch.exe) for (const g of overview.games.filter((x) => x.adapter === id)) g.exe = patch.exe;
      return delay(mockEmuEntries().find((e) => e.id === id)!, 300);
    }
    case "emulator_remove": {
      const id = args.id as string;
      overview.games = overview.games.filter((g) => g.adapter !== id);
      mockEmuGone.add(id);
      return delay(undefined, 400);
    }
    case "game_file": {
      // As if the file were a Switch game Ryujinx plays (or, for one of a listed game, that game).
      const file = args.path as string;
      if (!/\.(nsp|xci|iso|rvz|wua|rpx)$/i.test(file)) return delay(null);
      const g = byEmulator(mockEmulatorGames((args.key as string | null) ?? "ryujinx")[0]);
      return delay<Found>({ ...g, args: `"${file}"` }, 300);
    }
    case "pick_game_file":
      return delay(args.programs ? "D:\\Games\\Switch\\MHGU [0100770008dd8000].nsp" : "D:\\Games\\Switch\\Stardew Valley.nsp");
    case "steam_cloud_add":
      return delay(mockSteamAddKnown(args.appids as number[]), 600);
    case "steam_cloud_found": {
      const a = steamCloudApps.find((x) => x.appid === args.appid);
      return delay(a ? found(`steam:${a.appid}`, a.name, "steam", { storeGame: true, storeAppid: a.appid, install: `D:\\SteamLibrary\\steamapps\\common\\${a.name}` }) : null, 200);
    }
    case "steam_cloud_backup_all":
      return delay(mockSteamAddKnown(steamCloudApps.filter((a) => !a.key).map((a) => a.appid)), 900);
    case "steam_cloud_status":
      return delay(mockSteamStatus(key), 200);
    case "steam_cloud_take_over":
      if (args.viaPlugin) mockPluginCloud(key, false);
      return delay(mockSteamTakeOver(key, args.wrapper !== false), 1200);
    case "steam_cloud_hand_back": {
      const a = steamCloudApps.find((x) => x.key === key);
      if (args.viaPlugin) mockPluginCloud(key, true);
      if (a) a.state = "backup";
      mockNoWrapper.delete(key);
      return delay(mockSteamStatus(key), 800);
    }
    case "steam_cloud_open_properties": {
      // As if the user then flipped the game's Steam Cloud switch in Steam.
      const a = steamCloudApps.find((x) => x.key === key);
      if (a) a.cloudEnabled = !a.cloudEnabled;
      return delay(undefined, 200);
    }
    case "steam_cloud_take_over_all":
      return delay<SteamCloudDone[]>(
        steamCloudApps
          .filter((a) => a.state === "backup")
          .map((a) => {
            try {
              if (args.viaPlugin) mockPluginCloud(a.key!, false);
              mockSteamTakeOver(a.key!);
              return { appid: a.appid, key: a.key, error: null, savesUnknown: false };
            } catch (e) {
              return { appid: a.appid, key: a.key, error: String(e), savesUnknown: false };
            }
          }),
        1500,
      );
    case "steam_add_game":
      return delay(3000000001, 800);
    case "steam_remove_game":
      return delay(undefined, 500);
    // Steam zeroed Ocarina of Time's playtime (the scene that shows the offer to put it back).
    case "steam_playtime_gap":
      return delay(mockScene === "game-steam-playtime" && key === "zelda-oot-longshot" && !mockPlaytimeRestored ? { steamMinutes: 54, expectedMinutes: 1379 } : null);
    case "steam_playtime_restore":
      mockPlaytimeRestored = true;
      return delay(1379, 900);
    case "set_game_exe": {
      const g = overview.games.find((x) => x.key === key);
      if (g) Object.assign(g, { exe: args.path as string, exeExists: true, playable: true });
      if (g && args.file) Object.assign(g, { args: `"${args.file as string}"` });
      return delay(undefined);
    }
    case "relocate_auto": {
      const g = overview.games.find((x) => x.key === key);
      // An emulator's game without its game file: found in the emulator's folders.
      if (g?.source.kind === "emulator" && !g.playable)
        return delay({ exe: g.exe ?? "C:\\Program Files\\PPSSPP\\PPSSPPWindows64.exe", file: `D:\\ROMs\\${g.name}.iso` });
      return delay(key === "starfield" ? null : { exe: "C:\\Users\\me\\Desktop\\Switch\\fefw-recomp-0.2.8\\fefw.exe", file: null });
    }
    case "save_settings": {
      const patch = args.patch as SettingsPatch;
      if (patch.steamAutoBackup !== undefined) mockSteamAuto = patch.steamAutoBackup;
      if (patch.ruleUpdates !== undefined) mockRuleUpdates = patch.ruleUpdates;
      if (patch.autostart !== undefined) mockAutostart = patch.autostart;
      return delay(undefined);
    }
    case "update_game": {
      const g = overview.games.find((x) => x.key === key);
      const patch = args.patch as GamePatch;
      // A rename keeps the old name as the one it is matched by; Steam's shortcut follows (steam_rename).
      if (g && patch.name?.trim() && patch.name.trim() !== g.name) {
        g.title ??= g.name;
        g.name = patch.name.trim();
        if (g.steam) g.steam = { ...g.steam, name: g.name, wanted: g.name };
      }
      if (g && patch.autoSync !== undefined) g.autoSync = patch.autoSync;
      if (g && patch.source !== undefined) g.source = { ...g.source, label: patch.source.trim() || null };
      return delay(undefined);
    }
    default:
      return delay(null);
  }
}

// Screenshots: generated pictures (a gradient per screenshot).
const shotHues = [205, 28, 140, 265, 350, 90];
function shotImage(name: string, thumb: boolean): string {
  const n = [...name].reduce((a, c) => a + c.charCodeAt(0), 0);
  const h = shotHues[n % shotHues.length];
  const [w, hgt] = thumb ? [200, 112] : [1280, 720];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${hgt}" viewBox="0 0 16 9"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${h},55%,42%)"/><stop offset="1" stop-color="hsl(${(h + 60) % 360},45%,18%)"/></linearGradient></defs><rect width="16" height="9" fill="url(#g)"/><circle cx="${4 + (n % 8)}" cy="3" r="1.4" fill="hsla(${h},80%,85%,.55)"/><path d="M0 9 L5 5 L8 7 L12 3 L16 6 L16 9Z" fill="hsla(${h},40%,10%,.6)"/></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

function mockGallery(key: string): Gallery {
  const shots = [
    ["20261122223831_1.jpg", "d-mock", "DESKTOP-MAIN", true, true],
    ["20261122153202_1.jpg", "d-mock", "DESKTOP-MAIN", true, true],
    ["20261121201544_1.jpg", "d-laptop", "LAPTOP", true, true],
    ["20261120175013_1.jpg", "d-mock", "DESKTOP-MAIN", true, false],
    ["20261120172408_1.jpg", "d-laptop", "LAPTOP", false, true],
    ["20261120164625_1.jpg", "d-mock", "DESKTOP-MAIN", true, true],
  ] as const;
  const parse = (n: string) => new Date(+n.slice(0, 4), +n.slice(4, 6) - 1, +n.slice(6, 8), +n.slice(8, 10), +n.slice(10, 12)).toISOString();
  return {
    shots: shots.map(([name, device, deviceName, onThisPc, inCloud]) => ({
      name,
      device,
      deviceName,
      size: 900_000 + name.length * 31_000,
      takenAt: parse(name),
      onThisPc,
      inCloud,
      hasThumb: true,
      thumbUrl: onThisPc ? shotImage(name, true) : null,
    })),
    mode: "sync",
    linked: key !== "custom",
    folder: "C:\\Program Files (x86)\\Steam\\userdata\\12345678\\760\\remote\\17521518688375668736\\screenshots",
    cloudBytes: 5_400_000,
    cloudError: null,
  };
}
