// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudNow } from "./SteamCloudNow";
import type { SteamCloudState } from "./SteamCloudState";
import type { SteamCloudUnsure } from "./SteamCloudUnsure";

/**
 * A game Steam installed on this device.
 */
export type SteamCloudApp = { appid: number, name: string, 
/**
 * Its library entry, once it was added.
 */
key: string | null, state: SteamCloudState, 
/**
 * How Steam's last cloud sync of it went (`synchronized`, …).
 */
syncState: string | null, 
/**
 * How Steam Cloud stands with it.
 */
cloud: SteamCloudNow, 
/**
 * Steam Cloud keeps its saves on this device, or may: added, it is backed
 * up; otherwise it is synced ([`add`]).
 */
cloudUsed: boolean, 
/**
 * Why it can't be told just now whether Steam Cloud is on for it.
 */
unsure?: SteamCloudUnsure, 
/**
 * Its library entry syncs or backs up by itself (not: by hand only).
 */
autoSync: boolean, 
/**
 * Its icon as Steam keeps it ([`crate::steamlibcache`]), filled in by
 * the app.
 */
icon?: string, };
