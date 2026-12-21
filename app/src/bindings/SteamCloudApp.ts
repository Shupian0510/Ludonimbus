// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudShown } from "./SteamCloudShown";
import type { SteamCloudState } from "./SteamCloudState";

/**
 * A game Steam installed on this device.
 */
export type SteamCloudApp = { appid: number, name: string, 
/**
 * Its library entry, once it was added.
 */
key: string | null, state: SteamCloudState, 
/**
 * What the window shows of it, as [`StoreStatus::shown`] says.
 */
shown: SteamCloudShown, 
/**
 * How Steam's last cloud sync of it went (`synchronized`, …).
 */
syncState: string | null, 
/**
 * Its own Steam Cloud switch.
 */
cloudEnabled: boolean, 
/**
 * Steam Cloud keeps it ([`AppCloud::used`]).
 */
cloudUsed: boolean, 
/**
 * Ludonimbus lets go of it only by giving it back to Steam Cloud first
 * ([`gives_cloud_back`]), as [`StoreStatus::gives_cloud_back`] says.
 */
givesCloudBack: boolean, 
/**
 * Its library entry syncs or backs up by itself (not: by hand only).
 */
autoSync: boolean, 
/**
 * Its icon as Steam keeps it ([`crate::steamlibcache`]), filled in by
 * the app.
 */
icon?: string, };
