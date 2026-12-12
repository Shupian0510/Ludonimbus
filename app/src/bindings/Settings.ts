// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { CloudConfig } from "./CloudConfig";
import type { PreviousCloud } from "./PreviousCloud";
import type { Retention } from "./Retention";
import type { ScreenshotMode } from "./ScreenshotMode";
import type { SteamCollections } from "./SteamCollections";

export type Settings = { deviceId: string, deviceName: string, retention: Retention, networkTimeoutSecs: number, steamRoot: string | null, 
/**
 * The Steam folder was picked in Settings (not auto-detected).
 */
steamRootCustom: boolean, steamAccount: string | null, cloud: CloudConfig, 
/**
 * Cloud used before the last switch whose data can still be copied.
 */
previousCloud: PreviousCloud | null, googleBuiltin: boolean, 
/**
 * Google Drive can be connected with a code shown on screen (the big
 * screen): a TV client is built into this release.
 */
googleTv: boolean, 
/**
 * A Baidu Netdisk app is built into this release.
 */
baiduBuiltin: boolean, 
/**
 * App name (= folder under 「我的应用数据」) of the built-in Baidu app.
 */
baiduAppName: string, dataDir: string, runnerPath: string, runnerExists: boolean, ludusavi: string | null, version: string, screenshots: ScreenshotMode, 
/**
 * Games new to this device keep their saves to themselves.
 */
independentSaves: boolean, 
/**
 * Versions whose saves are known to fit sync with each other by themselves.
 */
crossSync: boolean, 
/**
 * Before playing, how long the launch wrapper waits for the cloud.
 */
launchWaitSecs: number, 
/**
 * After playing, how long it waits for the upload before handing it over.
 */
exitWaitSecs: number, 
/**
 * After playing, always wait until the upload is done.
 */
waitForUpload: boolean, 
/**
 * In the tray: a notification when a game gets newer saves in the cloud.
 */
cloudNewerNotifications: boolean, 
/**
 * Games are backed up while they are played, too; `null` where that
 * isn't done (Windows), and the switch is hidden.
 */
backupWhilePlaying: boolean | null, 
/**
 * Games Steam installs from now on are backed up by themselves.
 */
steamAutoBackup: boolean, 
/**
 * Newer game rules are downloaded once a day.
 */
ruleUpdates: boolean, 
/**
 * When the game rules in use were last changed (seconds since 1970); 0
 * when not known.
 */
rulesVersion: number, 
/**
 * The library's collection in Steam (through the Steam plugin).
 */
steamCollections: SteamCollections, 
/**
 * Ludonimbus starts with the computer, in the tray; `null` where it
 * can't (the Flatpak), and the switch is hidden.
 */
autostart: boolean | null, };
