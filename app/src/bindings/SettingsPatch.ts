// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { ScreenshotMode } from "./ScreenshotMode";

/**
 * What to change in the settings. A missing field stays as it is.
 */
export type SettingsPatch = { deviceName?: string, keepRecent?: number, keepDailyDays?: number, networkTimeoutSecs?: number, steamAccount?: string, screenshots?: ScreenshotMode, independentSaves?: boolean, crossSync?: boolean, launchWaitSecs?: number, exitWaitSecs?: number, waitForUpload?: boolean, cloudNewerNotifications?: boolean, backupWhilePlaying?: boolean, steamAutoBackup?: boolean, ruleUpdates?: boolean, 
/**
 * The library's collection in Steam: on or off (off deletes it in Steam).
 */
steamCollectionsEnabled?: boolean, 
/**
 * Its name (renamed in Steam too).
 */
steamCollectionsName?: string, 
/**
 * Start with the computer (the system's own setting, not the configuration).
 */
autostart?: boolean, };
