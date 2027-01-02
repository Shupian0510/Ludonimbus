// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudNow } from "./SteamCloudNow";
import type { SteamCloudState } from "./SteamCloudState";
import type { SteamCloudUnsure } from "./SteamCloudUnsure";

export type StoreView = { appid: number, mode: SteamCloudState, 
/**
 * Its launch options are meant to go through the wrapper.
 */
wrapper: boolean, 
/**
 * How Steam Cloud stands with it.
 */
cloud: SteamCloudNow, 
/**
 * Why that can't be told just now. A game Ludonimbus syncs is only
 * uploaded until it can.
 */
unsure?: SteamCloudUnsure, };
