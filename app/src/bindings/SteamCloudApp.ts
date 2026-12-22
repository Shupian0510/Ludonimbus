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
 * What is shown of it, as on its page ([`StoreStatus::shown`]).
 */
shown: SteamCloudShown, 
/**
 * Its icon as Steam keeps it ([`crate::steamlibcache`]), filled in by
 * the app.
 */
icon?: string, };
