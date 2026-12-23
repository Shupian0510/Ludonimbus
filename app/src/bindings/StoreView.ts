// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudShown } from "./SteamCloudShown";

/**
 * A game Steam installed, as the window knows it: by what follows from its
 * settings and from Steam's ([`Standing`]), never by its settings alone,
 * which don't say who syncs it.
 */
export type StoreView = { appid: number, 
/**
 * Its launch options are meant to go through the wrapper.
 */
wrapper: boolean, shown: SteamCloudShown, };
