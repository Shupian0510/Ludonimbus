// The commands of the desktop app (app/src-tauri). The types of what they
// take and return are generated from the Rust types (src/bindings,
// docs/development.md); the few declared here are made from those.
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import type {
  AccountInfo,
  AdapterInfo,
  ArtChoice,
  ArtGame,
  ArtView,
  BatchResult,
  CloudConfig,
  CloudGame,
  CloudGameInfo,
  CloudLibrary,
  CollectionsInSteam,
  CollectionStats,
  CollectionsView,
  DeckyInstalled,
  DeviceGames,
  DeviceInfo,
  DirListing,
  EmulatorHere,
  EpicStatus,
  XboxDeviceCode,
  XboxStatus,
  PlatformFind,
  PlatformView,
  Found,
  Gallery,
  GameFolder,
  GamePatch,
  HandheldInfo,
  HandheldMode,
  ImportItem,
  ImportProgress,
  ReportDraft,
  ReportKind,
  LaunchInfo,
  GameDevices,
  GameSync,
  LocalFiles,
  MigrateReport,
  NewerVersion,
  NxStatus,
  Onboarding,
  OpenListInfo,
  OtherInstall,
  OtherSaves,
  Outcome,
  Overview,
  Pause,
  PlacesBefore,
  PlayerSaves,
  SaveCandidate,
  SaveFolders,
  SaveSources,
  SaveTitle,
  ScreenshotReport,
  Seen,
  Settings,
  SettingsPatch,
  SgdbGame,
  SgdbImage,
  SgdbStatus,
  ShortcutView,
  SnapshotList,
  SnapshotMeta,
  SnapshotSummary,
  StatusReport,
  SteamAccounts,
  SteamAddResult,
  SteamArtOutcome,
  SteamArtState,
  SteamCloudApp,
  SteamCloudBack,
  SteamCloudDone,
  SteamCloudStatus,
  SteamPluginInstall,
  SteamPlaytimeGap,
  SteamPluginStatus,
  SyncFolder,
  TransferPlan,
  TrashedSnapshot,
  RulesStatus,
  UpdateInfo,
} from "./bindings";

export type {
  AccountInfo,
  AdapterInfo,
  ArtBy,
  ArtChoice,
  ArtGame,
  BaiduDeviceCode,
  BatchResult,
  BrowsePlace,
  CloudConfig,
  CloudGame,
  CloudGameInfo,
  CloudKind,
  CloudLibrary,
  CloudOnlyView,
  CollectionsInSteam,
  CollectionStats,
  CollectionsView,
  CollectionView,
  ConflictInfo,
  DeckyInfo,
  DeckyInstalled,
  DeviceGames,
  DeviceHas,
  DeviceInfo,
  DirEntry,
  DirListing,
  EmulatorHere,
  EpicStatus,
  GoogleDeviceCode,
  XboxDeviceCode,
  XboxStatus,
  PlatformDir,
  PlatformFind,
  PlatformView,
  FileEntry,
  Found,
  Gallery,
  GameFolder,
  GameSource,
  GameView,
  HandheldInfo,
  HandheldMode,
  ImportItem,
  ImportProgress,
  ImportStep,
  ReportDraft,
  ReportKind,
  Health,
  LaunchInfo,
  LineKind,
  GameDevices,
  GameSync,
  LocalFile,
  MigrateProgress,
  MigrateReport,
  MillenniumInstall,
  NewerElsewhere,
  NewerVersion,
  NxStatus,
  OpenListInfo,
  OtherInstall,
  OtherSave,
  Outcome,
  Overview,
  PlatformMark,
  PlayerSaves,
  PlaytimeDevice,
  PlaytimeSummary,
  PromptCompare,
  PromptRequest,
  PromptSide,
  SaveBind,
  SaveCandidate,
  SaveFormat,
  SaveSource,
  SaveSources,
  SaveTake,
  SaveTitle,
  ScreenshotMode,
  ScreenshotReport,
  Seen,
  Settings,
  SettingsPatch,
  SgdbGame,
  Skip,
  SgdbImage,
  ShortcutView,
  Shot,
  SnapshotList,
  SnapshotMeta,
  SnapshotSummary,
  SourceKind,
  Status,
  StatusReport,
  SteamAccount,
  SteamArtOutcome,
  SteamArtState,
  SteamCloudApp,
  SteamCloudBack,
  SteamCloudDone,
  SteamCloudLeaving,
  SteamCloudNow,
  SteamCloudShown,
  SteamCloudState,
  SteamCloudStatus,
  SteamCloudUnsure,
  SteamCloudUse,
  SteamGameSyncs,
  SteamPluginProgress,
  SteamPlaytimeGap,
  SteamPluginStatus,
  SteamUseFirst,
  SteamUseFirsts,
  SteamWrapperHealth,
  SyncEvent,
  SyncFolder,
  TransferPlan,
  TrashedSnapshot,
  Trigger,
  UnsentSave,
  RulesStatus,
  UpdateInfo,
  UpdateProgress,
} from "./bindings";

/** True inside the Tauri app; false when the UI runs in a plain browser (dev preview). */
export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (inTauri) return tauriInvoke<T>(cmd, args);
  const { mockInvoke } = await import("./mock");
  return (await mockInvoke(cmd, args)) as T;
}

/** How each platform the versions name is shown. */
export type PlatformMarks = SnapshotList["platforms"];

/** The artwork kinds a game has. */
export type ArtKind = keyof ArtView;

/** The library's shelves the user sorts games onto (ludonimbus_core::shelf): 「收藏」, a collection of the user's, a place in the user's own order. */
export type Shelf = "favorite" | "pinned" | `col:${string}` | `ord:${string}`;

/** One of the collections (ludonimbus_core::collections): the one in Steam with every game of the library, 「收藏」, or one of the user's. */
export type CollectionId = "library" | "favorite" | `col:${string}`;

/** The clouds connected with an address and a secret (`cloud_test`, `cloud_connect`). */
export type WebDavConfig = Extract<CloudConfig, { kind: "webDav" }>;
export type S3Config = Extract<CloudConfig, { kind: "s3" }>;

/**
 * What the user sees on a card made from `check` (the cloud's side and the
 * saves here), for a choice made from it: the sync does it only while that
 * still holds. `null` when the check doesn't say both.
 */
export function seenOf(check?: StatusReport | null): Seen | null {
  return check?.head && check.localHash ? { cloud: check.head.id, local: check.localHash } : null;
}

export const api = {
  overview: () => invoke<Overview>("get_overview"),
  /** Pause syncing on this device, or go on (ludonimbus_core::pause). */
  setSyncPaused: (paused: boolean) => invoke<Pause | null>("set_sync_paused", { paused }),
  check: (key: string) => invoke<StatusReport>("check_game", { key }),
  /** A side the user picked ("local", "cloud") carries what they saw ({@link seenOf}): done only while that holds, else the outcome is "changed". */
  sync: (key: string, resolution: "auto" | "local" | "cloud" = "auto", seen: Seen | null = null) =>
    invoke<Outcome>("sync_game", { key, resolution, seen }),
  backup: (key: string, comment: string) => invoke<Outcome>("backup_game", { key, comment }),
  /** Which devices and other versions of the game this one syncs with, and which it could (「同步」 on its page). */
  gameSync: (key: string) => invoke<GameSync>("game_sync", { key }),
  /** Turn syncing with another version (its id in {@link gameSync}) on or off, for this version on every device. */
  turnSync: (key: string, version: string, on: boolean) => invoke<Outcome>("turn_sync", { key, version, on }),
  /** The other devices that have this game, from their lists of games (no request to the cloud). */
  gameDevices: (key: string) => invoke<GameDevices>("game_devices", { key }),
  /** Online auto-sync of the save line the game follows here: for every device on it (sync/auto.rs). */
  setAutoSync: (key: string, on: boolean) => invoke<void>("set_auto_sync", { key, on }),
  /** The window came to the front: the background looks for the other devices' news now. */
  wakeBackground: () => invoke<void>("wake_background"),
  otherSaves: (key: string) => invoke<OtherSaves>("other_saves", { key }),
  /** Take back the last time saves of the cloud replaced the ones here. */
  undoReplace: (key: string) => invoke<Outcome>("undo_replace", { key }),
  /** Start the game: through Steam when it is Steam's or in Steam, else through the launch wrapper (big screen 「开始游戏」). */
  launchGame: (key: string) => invoke<void>("launch_game", { key }),
  /** Make a version of another save line the progress here. */
  takeSave: (key: string, line: string, id: string) => invoke<Outcome>("take_save", { key, line, id }),
  /** Who this device syncs the game with: the other devices, nobody (a line of its own), or only the devices on a line another one keeps. */
  useLine: (key: string, choice: { kind: "shared" } | { kind: "independent"; name?: string } | { kind: "follow"; line: string }) =>
    invoke<Outcome>("use_game_line", {
      key,
      kind: choice.kind,
      line: choice.kind === "follow" ? choice.line : null,
      name: choice.kind === "independent" ? (choice.name ?? null) : null,
    }),
  snapshots: (key: string) => invoke<SnapshotList>("list_snapshots", { key }),
  snapshot: (key: string, id: string) => invoke<SnapshotMeta>("get_snapshot", { key, id }),
  restore: (key: string, id: string) => invoke<Outcome>("restore_snapshot", { key, id }),
  setSnapshot: (key: string, id: string, patch: { locked?: boolean; comment?: string }) =>
    invoke<void>("set_snapshot", { key, id, locked: patch.locked ?? null, comment: patch.comment ?? null }),
  /** Moves the version to 「最近删除」. */
  deleteSnapshot: (key: string, id: string) => invoke<void>("delete_snapshot", { key, id }),
  /** Moves several versions to 「最近删除」 at once; the newest and kept ones stay (counted as refused). */
  deleteSnapshots: (key: string, ids: string[]) => invoke<BatchResult>("delete_snapshots", { key, ids }),
  /** Keeps several versions at once (each with its name), or stops keeping them. */
  keepSnapshots: (key: string, ids: string[], kept: boolean) => invoke<BatchResult>("keep_snapshots", { key, ids, kept }),
  deletedSnapshots: (key: string) => invoke<TrashedSnapshot[]>("deleted_snapshots", { key }),
  /** Resolves to whether the version was also locked (so retention keeps it). */
  restoreDeletedSnapshot: (key: string, id: string) => invoke<boolean>("restore_deleted_snapshot", { key, id }),
  purgeDeletedSnapshot: (key: string, id: string) => invoke<void>("purge_deleted_snapshot", { key, id }),
  /** Games only the cloud has, deleted from the library into 「最近删除」 (cloudtrash.rs). */
  deleteCloudGames: (keys: string[]) => invoke<void>("delete_cloud_games", { keys }),
  restoreCloudGames: (keys: string[]) => invoke<void>("restore_cloud_games", { keys }),
  /** For good; `true`: a device uploaded to it since it was deleted, so it is back in the library instead. */
  purgeCloudGame: (key: string) => invoke<boolean>("purge_cloud_game", { key }),
  /** Save one version as a .lnsave file (to keep, or to give to someone); the path, or null when cancelled. */
  exportSnapshot: (key: string, id: string) => invoke<string | null>("export_snapshot", { key, id }),
  /** Take in a .lnsave file the user picks, beside the game's history; its id, or null when cancelled. */
  importSharedSave: (key: string) => invoke<string | null>("import_shared_save", { key }),
  /** Save the files a version that couldn't be uploaded complete has on this PC as a zip; the path, or null when cancelled. */
  exportUnsent: (key: string, id: string) => invoke<string | null>("export_unsent", { key, id }),
  /** Stop listing a version that couldn't be uploaded complete (its local copy stays). */
  dismissUnsent: (key: string, id: string) => invoke<void>("dismiss_unsent", { key, id }),
  localFiles: (key: string) => invoke<LocalFiles>("local_files", { key }),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  openSaveFolder: (key: string) => invoke<void>("open_save_folder", { key }),
  steamAccounts: () => invoke<SteamAccounts>("steam_accounts"),
  steamShortcuts: (account: string) => invoke<ShortcutView[]>("steam_shortcuts", { account }),
  addFromShortcut: (args: {
    account: string;
    appid: number;
    name?: string | null;
    adapter?: string | null;
    saves?: string[];
    key?: string | null;
  }) =>
    invoke<string>("add_from_shortcut", {
      account: args.account,
      appid: args.appid,
      name: args.name ?? null,
      adapter: args.adapter ?? null,
      saves: args.saves ?? [],
      key: args.key ?? null,
    }),
  addCustom: (name: string, exe: string | null, saves: string[], ludusaviTitle: string | null) =>
    invoke<string>("add_custom", { name, exe, saves, ludusaviTitle }),
  cloudGames: () => invoke<CloudGame[]>("cloud_games"),
  refreshCloudLibrary: () => invoke<CloudLibrary>("refresh_cloud_library"),
  collectionStats: () => invoke<CollectionStats>("collection_stats"),
  /** Put games (all versions of each) on a shelf of the library (「收藏」 `favorite`, 「置顶」 `pinned`), or take them off: on every device. */
  setShelf: (keys: string[], tag: Shelf, on: boolean) => invoke<void>("set_shelf", { keys, tag, on }),
  /** Show a collection in the library and in Steam, or not (left out: as it is), on every device; its games stay in it. */
  collectionShow: (id: CollectionId, where: { steam?: boolean; library?: boolean }) => invoke<CollectionsView>("collection_show", { id, steam: where.steam ?? null, library: where.library ?? null }),
  collectionCreate: (name: string) => invoke<CollectionsView>("collection_create", { name }),
  /** Rename a collection on every card that has it, and in Steam. */
  collectionRename: (id: CollectionId, name: string) => invoke<CollectionsView>("collection_rename", { id, name }),
  /** Delete one of the user's collections: its games stay in the library. */
  collectionDelete: (id: CollectionId) => invoke<CollectionsView>("collection_delete", { id }),
  /** When changes to the collections get into the Steam here, and which are still there although they are off. */
  collectionsInSteam: () => invoke<CollectionsInSteam>("collections_in_steam"),
  cloudGameInfo: (key: string) => invoke<CloudGameInfo>("cloud_game_info", { key }),
  otherInstalls: (key: string | null) => invoke<OtherInstall[]>("other_installs", { key }),
  /** The saves of the players of a Switch, for 「存档转换」 (players.rs). Asks the cloud. */
  playerSaves: () => invoke<PlayerSaves[]>("player_saves"),
  /** The newest save of a version that is only in the cloud, for 「存档转换」 to take: where the version syncs now. */
  newestToConvert: (key: string) => invoke<SnapshotSummary | null>("newest_to_convert", { key }),
  addInstall: (id: string) => invoke<string>("add_install", { id }),
  linkGames: (keys: string[]) => invoke<void>("link_games", { keys }),
  unlinkGame: (key: string) => invoke<void>("unlink_game", { key }),
  /** The save migration screen: where each file goes and why, what stays, what stops it now. */
  migrationPlan: (request: MigrationRequest) => invoke<TransferPlan>("migration_plan", { request }),
  /** What stops it of what can change while the screen is open (a game or the Xbox app running, a sync). */
  migrationBlockers: (request: MigrationRequest) => invoke<MigrationBlocker[]>("migration_blockers", { request }),
  /** Checked again, then written (the target's saves kept first); a failure is in the report. */
  migrationRun: (request: MigrationRequest) => invoke<MigrationReport>("migration_run", { request }),
  /** Conversions into games outside the library whose saves before are kept on this PC, newest first. */
  keptConversions: () => invoke<KeptConversion[]>("kept_conversions"),
  /** Take such a conversion back: the game's saves as they were. Its name. */
  undoConversion: (id: string) => invoke<string>("undo_conversion", { id }),
  requestInstall: (key: string) => invoke<void>("game_backup_request_install", { key }),
  launchMode: () => invoke<LaunchInfo>("launch_mode"),
  promptAnswer: (choice: string | null) => invoke<void>("prompt_answer", { choice }),
  /** The question is on screen: the wrapper stops waiting to ask with a system dialog instead. */
  promptShown: () => invoke<void>("prompt_shown"),
  setFullscreen: (on: boolean) => invoke<void>("set_fullscreen", { on }),
  quitHandheld: () => invoke<void>("quit_handheld"),
  /** Linux: read the controllers in the app itself (pads.rs), as `pad` events; whether it does. */
  padsStart: () => invoke<boolean>("pads_start"),
  handheldZoom: (on: boolean) => invoke<void>("handheld_zoom", { on }),
  /** One-click report: the draft, sending it through the relay, GitHub's page (core report.rs). */
  reportDraft: (kind: ReportKind, key: string | null, note: string | null) => invoke<ReportDraft>("report_draft", { kind, key, note }),
  reportSend: (kind: ReportKind, title: string, body: string, key: string | null, withSaves: boolean) =>
    invoke<string>("report_send", { kind, title, body, key, withSaves }),
  reportIssuePage: (kind: ReportKind, title: string) => invoke<string>("report_issue_page", { kind, title }),
  handheldInfo: () => invoke<HandheldInfo>("handheld_info"),
  setHandheldMode: (mode: HandheldMode) => invoke<void>("set_handheld_mode", { mode }),
  steamAddLudonimbus: (account: string, closeSteam: boolean) => invoke<number>("steam_add_ludonimbus", { account, closeSteam }),
  /** Opens a terminal that installs the Decky plugin; whether the background service, set up first, keeps running after logging out (null: it was there). */
  deckyInstall: () => invoke<DeckyInstalled>("decky_install"),
  /** Where the Decky plugin's ZIP file went. */
  deckySaveZip: () => invoke<string>("decky_save_zip"),
  /** Whether the background service keeps running after logging out. */
  serviceInstall: () => invoke<boolean>("service_install"),
  newerVersion: (key: string) => invoke<NewerVersion | null>("newer_version", { key }),
  dismissNewer: (key: string, id: string) => invoke<void>("dismiss_newer", { key, id }),
  // The other sources of a game's saves (the Saves tab's groups) and the newer progress among them (the hint row).
  saveSources: (key: string) => invoke<SaveSources>("save_sources", { key }),
  nxStatus: () => invoke<NxStatus>("nx_status"),
  nxSetEnabled: (enabled: boolean) => invoke<NxStatus>("nx_set_enabled", { enabled }),
  nxStartPairing: () => invoke<NxStatus>("nx_start_pairing"),
  nxCancelPairing: () => invoke<NxStatus>("nx_cancel_pairing"),
  nxRemoveDevice: (id: string) => invoke<NxStatus>("nx_remove_device", { id }),
  nxRenameDevice: (id: string, name: string) => invoke<NxStatus>("nx_rename_device", { id, name }),
  nxSetUser: (id: string, uid: string, sync: boolean, separate: boolean) => invoke<NxStatus>("nx_set_user", { id, uid, sync, separate }),
  /** A Switch that reaches the cloud itself while this PC is away (protocol 4, core consoles.rs). */
  nxSetDirect: (id: string, on: boolean) => invoke<NxStatus>("nx_set_direct", { id, on }),
  nxRunInbox: () => invoke<NxStatus>("nx_run_inbox"),
  /** What the window was last told about the Switches' inboxes (`nx-inbox`), for a window opened since. */
  nxInboxNews: () => invoke<import("./bindings").NxInboxNews | null>("nx_inbox_news"),
  addFromCloud: (key: string, account: string | null, appid: number | null, exe: string | null) =>
    invoke<string>("add_from_cloud", { key, account, appid, exe }),
  /** Several of the cloud's games at once, with their saves; how far each is comes as `import-progress` (importRun.ts). */
  importGames: (items: ImportItem[]) => invoke<ImportProgress[]>("import_games", { items }),
  updateGame: (key: string, patch: GamePatch) => invoke<void>("update_game", { key, patch }),
  /** What became of Steam Cloud for a game Steam installed, which Ludonimbus may have had off. */
  removeGame: (key: string) => invoke<SteamCloudBack>("remove_game", { key }),
  relocateAuto: (key: string) => invoke<import("./bindings").Located | null>("relocate_auto", { key }),
  /** `file`: the game file its emulator starts, when `relocateAuto` found one. */
  setGameExe: (key: string, path: string, file: string | null = null) => invoke<void>("set_game_exe", { key, path, file }),
  pickExe: (start?: string | null) => invoke<string | null>("pick_exe", { start: start ?? null }),
  pickFolder: (title?: string, start?: string | null) =>
    invoke<string | null>("pick_folder", { title: title ?? null, start: start ?? null }),
  folderToPattern: (path: string, exe?: string | null) =>
    invoke<string>("folder_to_pattern", { path, exe: exe ?? null }),
  /** Where the cloud's saves the game page asks about go on this device (`GameView.unplaced`); the caller syncs after. */
  placeSavesHere: (key: string, folder: string) => invoke<void>("place_saves_here", { key, folder }),
  /** The folders on this device the game's saves are in. */
  saveFolders: (key: string) => invoke<SaveFolders>("save_folders", { key }),
  /** `folder` in the place of `from` (null: beside what there is). What it was before, for undo; null when it is that folder already. */
  changeSaveFolder: (key: string, from: string | null, folder: string) => invoke<PlacesBefore | null>("change_save_folder", { key, from, folder }),
  /** Back to the locations of the rule or Ludusavi's database. */
  resetSaveFolders: (key: string) => invoke<PlacesBefore>("reset_save_folders", { key }),
  putBackSaveFolders: (key: string, before: PlacesBefore) => invoke<void>("put_back_save_folders", { key, before }),
  /** The big screen's file browser: a folder's folders and the files with one of `exts` ("" no extension, "*" any; null: folders only). */
  browseDir: (path: string | null, exts: string[] | null, hidden: boolean) => invoke<DirListing>("browse_dir", { path, exts, hidden }),
  /** A web address as a QR code (an SVG image), for a step done on a phone. */
  qrSvg: (text: string) => invoke<string>("qr_svg", { text }),
  steamSetEnabled: (key: string, enabled: boolean, closeSteam: boolean) =>
    invoke<void>("steam_set_enabled", { key, enabled, closeSteam }),
  /** Give the game's Steam shortcut the name it should have now (after a rename): live through the Steam plugin when it can, else with Steam closed (`STEAM_RUNNING` unless `closeSteam`). */
  steamRename: (key: string, closeSteam: boolean) => invoke<boolean>("steam_rename", { key, closeSteam }),
  /** The playtime panel (core playfix.rs): where the game's time comes from, and the corrections. */
  playtimeDetail: (key: string) => invoke<import("./bindings").PlaytimeBreakdown>("playtime_detail", { key }),
  playtimeSources: (key: string) => invoke<import("./bindings").PlaytimeLinkSource[]>("playtime_sources", { key }),
  playtimeCandidates: (key: string, source: string) => invoke<import("./bindings").PlaytimeCandidate[]>("playtime_candidates", { key, source }),
  /** Leave a clock out of the game's time (`on`), or count it again. */
  playtimeExclude: (key: string, id: string, on: boolean) => invoke<import("./bindings").PlaytimeBreakdown>("playtime_exclude", { key, id, on }),
  /** Count a title of a platform for the game (`on`), or stop. */
  playtimeLink: (key: string, source: string, title: string, on: boolean) => invoke<import("./bindings").PlaytimeBreakdown>("playtime_link", { key, source, title, on }),
  steamRepair: (key: string, closeSteam: boolean) => invoke<void>("steam_repair", { key, closeSteam }),
  /** Steam shows clearly less time for the game's shortcut than it had counted (it zeroed the count); null: it doesn't. */
  steamPlaytimeGap: (key: string) => invoke<SteamPlaytimeGap | null>("steam_playtime_gap", { key }),
  /** Put Steam's count back; errors start with STEAM_RUNNING while Steam runs and `closeSteam` is false. Returns Steam's minutes now. */
  steamPlaytimeRestore: (key: string, closeSteam: boolean) => invoke<number>("steam_playtime_restore", { key, closeSteam }),
  /** Games Steam installed and their state. */
  steamCloudApps: () => invoke<SteamCloudApp[]>("steam_cloud_apps"),
  /** Add games Steam installed, backup only. */
  steamCloudAdd: (appids: number[]) => invoke<SteamCloudDone[]>("steam_cloud_add", { appids }),
  /** A game Steam installed as the scan's results are: to look for its saves. */
  steamCloudFound: (appid: number) => invoke<Found | null>("steam_cloud_found", { appid }),
  steamCloudStatus: (key: string) => invoke<SteamCloudStatus>("steam_cloud_status", { key }),
  /**
   * Let Ludonimbus keep the game's saves. Without `viaPlugin` Steam Cloud must be off for it already;
   * with it (the user confirmed) a connected Steam plugin turns it off and sets the launch options in
   * Steam. Errors start with STEAM_RUNNING (launch options in Steam's file: close Steam, see
   * withSteamClosed), STEAM_NOT_SYNCED or STEAM_CLOUD_ON.
   */
  steamCloudTakeOver: (key: string, wrapper: boolean, closeSteam: boolean, viaPlugin = false) =>
    invoke<SteamCloudStatus>("steam_cloud_take_over", { key, wrapper, closeSteam, viaPlugin }),
  /** Back to Steam Cloud: launch options as before, backup only; with `viaPlugin` Steam turns Steam Cloud on again. */
  steamCloudHandBack: (key: string, closeSteam: boolean, viaPlugin = false) =>
    invoke<SteamCloudStatus>("steam_cloud_hand_back", { key, closeSteam, viaPlugin }),
  /** Open the game's properties in Steam (its Steam Cloud switch is there). */
  steamCloudOpenProperties: (key: string) => invoke<void>("steam_cloud_open_properties", { key }),
  /** Every game Steam installed whose save location is known, backup only. */
  steamCloudBackupAll: () => invoke<SteamCloudDone[]>("steam_cloud_backup_all"),
  /** Take over every backed-up game; refused (STEAM_CLOUD_ON) unless Steam Cloud is off for all games, or `viaPlugin` and a Steam plugin turns it off for each. */
  steamCloudTakeOverAll: (wrapper: boolean, closeSteam: boolean, viaPlugin = false) =>
    invoke<SteamCloudDone[]>("steam_cloud_take_over_all", { wrapper, closeSteam, viaPlugin }),
  settings: () => invoke<Settings>("get_settings"),
  saveSettings: (patch: SettingsPatch) => invoke<void>("save_settings", { patch }),
  screenshots: (key: string) => invoke<Gallery>("screenshot_gallery", { key }),
  screenshotFetch: (key: string, device: string, name: string, thumb: boolean) =>
    invoke<string>("screenshot_fetch", { key, device, name, thumb }),
  screenshotSync: (key: string) => invoke<ScreenshotReport>("screenshot_sync", { key }),
  screenshotReveal: (key: string, device: string, name: string) => invoke<void>("screenshot_reveal", { key, device, name }),
  cloudUseFolder: (path: string) => invoke<void>("cloud_use_folder", { path }),
  cloudFolderSuggestions: () => invoke<SyncFolder[]>("cloud_folder_suggestions"),
  steamFindRoots: () => invoke<string[]>("steam_find_roots"),
  /** `null` goes back to auto-detecting; returns the Steam folder now in use. */
  steamSetRoot: (path: string | null) => invoke<string | null>("steam_set_root", { path }),
  cloudConnectGoogle: (clientId: string, clientSecret: string) =>
    invoke<string>("cloud_connect_google", { clientId, clientSecret }),
  /** Google Drive with a code shown on screen (`settings.googleTv`): the code arrives as `google-device-code`. */
  cloudConnectGoogleDevice: () => invoke<string>("cloud_connect_google_device"),
  cloudDisconnect: () => invoke<void>("cloud_disconnect"),
  cloudTest: (cloud: WebDavConfig | S3Config, secret: string) => invoke<AccountInfo>("cloud_test", { cloud, secret }),
  cloudConnect: (cloud: WebDavConfig | S3Config, secret: string) => invoke<string>("cloud_connect", { cloud, secret }),
  cloudMigrate: () => invoke<MigrateReport>("cloud_migrate"),
  cloudDismissPrevious: () => invoke<void>("cloud_dismiss_previous"),
  cloudConnectBaidu: (appKey: string, secretKey: string, appName: string) =>
    invoke<string>("cloud_connect_baidu", { appKey, secretKey, appName }),
  cloudCancelLogin: () => invoke<void>("cloud_cancel_login"),
  openlistStatus: () => invoke<OpenListInfo>("openlist_status"),
  openlistInstall: (zip: string | null) => invoke<void>("openlist_install", { zip }),
  openlistPickZip: () => invoke<string | null>("openlist_pick_zip"),
  cloudConnectQuark: () => invoke<string>("cloud_connect_quark"),
  /** Baidu Netdisk through OpenList, signed in on OpenList's token page. */
  cloudConnectBaiduOpenList: () => invoke<string>("cloud_connect_baidu_openlist"),
  scanQuick: () => invoke<Found[]>("scan_quick"),
  scanLudusavi: () => invoke<Found[]>("scan_ludusavi"),
  scanFolder: (path: string) => invoke<Found[]>("scan_folder", { path }),
  /** The game a program the user picked starts, as a scan finds one. */
  programFound: (path: string) => invoke<Found | null>("program_found", { path }),
  gameFolders: () => invoke<GameFolder[]>("game_folders"),
  addFound: (found: Found, choice: { name?: string; saves?: string[]; ludusaviTitle?: string | null; exe?: string | null } = {}) =>
    invoke<string>("add_found", {
      found,
      name: choice.name ?? found.name,
      saves: choice.saves ?? [],
      ludusaviTitle: choice.ludusaviTitle ?? null,
      exe: choice.exe ?? null,
    }),
  detectAdapter: (exe: string) => invoke<AdapterInfo | null>("detect_adapter", { exe }),
  /** The emulators here that keep saves by game, with their icons. */
  emulatorsHere: () => invoke<EmulatorHere[]>("emulators_here"),
  platforms: () => invoke<PlatformView[]>("platforms"),
  /** Read a platform's games from this folder too; how many are there. */
  platformAddDir: (platform: string, dir: string) => invoke<number>("platform_add_dir", { platform, dir }),
  platformRemoveDir: (platform: string, dir: string) => invoke<void>("platform_remove_dir", { platform, dir }),
  /** "Find again": the platform's program and games, in its usual folders on every drive too. */
  platformFind: (platform: string) => invoke<PlatformFind>("platform_find", { platform }),
  /** The games with saves in one emulator's data folder. */
  emulatorGames: (key: string, exe: string | null) => invoke<Found[]>("emulator_games", { key, exe }),
  /** A game file picked by hand as a game to add (`key`/`exe`: of that emulator only). */
  gameFile: (path: string, key?: string, exe?: string | null) => invoke<Found | null>("game_file", { path, key: key ?? null, exe: exe ?? null }),
  /** Pick a game file an emulator starts (`programs`: a program too). */
  pickGameFile: (start: string | null, programs: boolean) => invoke<string | null>("pick_game_file", { start, programs }),
  saveSuggest: (name: string, exe: string | null, install: string | null) =>
    invoke<SaveCandidate[]>("savefind_suggest", { name, exe, install }),
  saveWatchStart: (exe: string | null, args: string | null, install: string | null) =>
    invoke<void>("savefind_watch_start", { exe, args, install }),
  saveWatchStop: () => invoke<SaveCandidate[]>("savefind_watch_stop"),
  saveTitles: (name: string, exe: string | null, install: string | null) =>
    invoke<SaveTitle[]>("savefind_titles", { name, exe, install }),
  exeInFolder: (path: string) => invoke<string | null>("exe_in_folder", { path }),
  sgdbStatus: () => invoke<SgdbStatus>("sgdb_status"),
  sgdbSetKey: (key: string) => invoke<void>("sgdb_set_key", { key }),
  sgdbClearKey: () => invoke<void>("sgdb_clear_key"),
  sgdbSearch: (term: string) => invoke<SgdbGame[]>("sgdb_search", { term }),
  sgdbImages: (gameId: number, kind: ArtKind) => invoke<SgdbImage[]>("sgdb_images", { gameId, kind }),
  /** `game`: the game on SteamGridDB the image is of, remembered for the game (the picker searches for it, automatic artwork comes from it). */
  artSetUrl: (key: string, kind: ArtKind, url: string, steam: boolean, game: ArtGame | null = null) =>
    invoke<SteamArtOutcome>("art_set_url", { key, kind, url, steam, game }),
  artSetFile: (key: string, kind: ArtKind, path: string, steam: boolean) => invoke<SteamArtOutcome>("art_set_file", { key, kind, path, steam }),
  artSteamState: (key: string) => invoke<SteamArtState>("art_steam_state", { key }),
  artSteamRestore: (key: string, kind: ArtKind) => invoke<SteamArtOutcome>("art_steam_restore", { key, kind }),
  /** Who chose each kind of a game's artwork (one entry per kind). */
  artChoices: (key: string) => invoke<ArtChoice[]>("art_choices", { key }),
  /** Back to automatic for one kind, on every device. */
  artAuto: (key: string, kind: ArtKind) => invoke<SteamArtOutcome>("art_auto", { key, kind }),
  pickImage: () => invoke<string | null>("pick_image"),
  steamAddGame: (key: string, account: string, closeSteam: boolean) =>
    invoke<number>("steam_add_game", { key, account, closeSteam }),
  steamAddGames: (keys: string[], account: string, autoArt: boolean, closeSteam: boolean) =>
    invoke<SteamAddResult[]>("steam_add_games", { keys, account, autoArt, closeSteam }),
  steamRemoveGame: (key: string, closeSteam: boolean) => invoke<void>("steam_remove_game", { key, closeSteam }),
  cloudAccount: () => invoke<AccountInfo>("cloud_account"),
  devices: () => invoke<DeviceInfo[]>("list_devices"),
  /** How many games each device has, from the devices' lists of games. */
  deviceGames: () => invoke<DeviceGames[]>("device_games"),
  /** Settings → Accounts: the Xbox network (commands/accounts.rs). */
  xboxStatus: () => invoke<XboxStatus>("xbox_status"),
  xboxSignInStart: () => invoke<XboxDeviceCode>("xbox_sign_in_start"),
  /** Waits until the code was entered on Microsoft's page (or the sign-in is cancelled). */
  xboxSignInWait: () => invoke<XboxStatus>("xbox_sign_in_wait"),
  xboxSignInCancel: () => invoke<void>("xbox_sign_in_cancel"),
  xboxSignOut: () => invoke<XboxStatus>("xbox_sign_out"),
  xboxRefresh: () => invoke<XboxStatus>("xbox_refresh"),
  /** Epic Games: Epic's login page in a private window; resolves once signed in (or cancelled / closed). */
  epicStatus: () => invoke<EpicStatus>("epic_status"),
  epicSignIn: () => invoke<EpicStatus>("epic_sign_in"),
  epicSignInCancel: () => invoke<void>("epic_sign_in_cancel"),
  epicSignOut: () => invoke<EpicStatus>("epic_sign_out"),
  epicRefresh: () => invoke<EpicStatus>("epic_refresh"),
  renameDevice: (id: string, name: string) => invoke<void>("rename_device", { id, name }),
  deleteDevice: (id: string) => invoke<void>("delete_device", { id }),
  ludusaviSearch: (query: string) => invoke<string[]>("ludusavi_search", { query }),
  steamPluginStatus: () => invoke<SteamPluginStatus>("steam_plugin_status"),
  steamPluginInstall: (closeSteam: boolean) => invoke<SteamPluginInstall>("steam_plugin_install", { closeSteam }),
  steamPluginRemove: (closeSteam: boolean) => invoke<void>("steam_plugin_remove", { closeSteam }),
  language: () => invoke<string>("get_language"),
  onboarding: () => invoke<Onboarding>("get_onboarding"),
  finishOnboarding: (usage: string[]) => invoke<void>("finish_onboarding", { usage }),
  setLanguage: (language: string) => invoke<void>("set_language", { language }),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  updateRules: () => invoke<RulesStatus>("update_rules"),
  installUpdate: () => invoke<void>("install_update"),
  /**
   * 「全部同步」 for one game: upload what changed here, write nothing into its saves, and say how it stands.
   * `cloud`: the one it was started for (`CloudView.id`); in another one nothing is uploaded.
   */
  uploadGame: (key: string, cloud?: string) => invoke<UploadResult>("upload_game", { key, cloud }),
  /** Whether the main desktop window is currently visible (false while hidden in the tray). */
  windowVisible: () => (inTauri ? tauriInvoke<boolean>("window_visible") : Promise.resolve(true)),
  /** The emulators on this device, with their games in the library. */
  emulatorList: () => invoke<EmulatorView[]>("emulator_list"),
  /** What a picked folder or program is: the emulator and every game it knows. */
  emulatorProbe: (path: string) => invoke<Probe>("emulator_probe", { path }),
  /** Keep the emulator at `exe` and add the chosen games ({@link EmuTitle.key}). */
  emulatorAdd: (exe: string, keys: string[]) => invoke<Added>("emulator_add", { exe, keys }),
  /** Every game an emulator knows, with the library games it already is. */
  emulatorTitles: (id: string) => invoke<EmuTitle[]>("emulator_titles", { id }),
  /** Change an emulator; a new program moves its games along. */
  emulatorUpdate: (id: string, patch: EntryPatch) => invoke<EmulatorEntry>("emulator_update", { id, patch }),
  /** Stop keeping an emulator: its games leave the library, their saves stay. */
  emulatorRemove: (id: string) => invoke<void>("emulator_remove", { id }),
};

export type { SyncBlock, SyncDevice, SyncRow, SyncVersion, UploadResult } from "./bindings";
import type { UploadResult } from "./bindings";
export type { Added, EmuTitle, EmulatorEntry, EmulatorView, EntryPatch, NameFrom, Probe } from "./bindings";
import type { Added, EmuTitle, EmulatorEntry, EmulatorView, EntryPatch, Probe } from "./bindings";
export type { KeptConversion, MatchBy, MigrationBlocker, MigrationLeft, MigrationReport, MigrationRequest, TransferItem } from "./bindings";
import type { KeptConversion, MigrationBlocker, MigrationReport, MigrationRequest } from "./bindings";

export { errorCode, errorText } from "./errors";
