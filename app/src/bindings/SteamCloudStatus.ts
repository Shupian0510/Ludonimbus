// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudNow } from "./SteamCloudNow";
import type { SteamCloudState } from "./SteamCloudState";
import type { SteamCloudUnsure } from "./SteamCloudUnsure";
import type { SteamPluginCaps } from "./SteamPluginCaps";
import type { SteamWrapperHealth } from "./SteamWrapperHealth";

/**
 * How a game Steam installed stands with Steam and Ludonimbus.
 */
export type SteamCloudStatus = { mode: SteamCloudState, syncState: string | null, 
/**
 * Steam's last cloud sync of the game left nothing behind.
 */
synchronized: boolean, 
/**
 * How Steam Cloud stands with it.
 */
cloud: SteamCloudNow, 
/**
 * Its own Steam Cloud switch isn't known to be off.
 */
cloudEnabled: boolean, 
/**
 * Steam Cloud keeps its saves on this device, or may: taking it over
 * waits for Steam's last sync of it. (Not: the game has none, or that is
 * off and Steam never synced it here.)
 */
cloudUsed: boolean, 
/**
 * The account's Steam Cloud switch isn't known to be off.
 */
globalEnabled: boolean, 
/**
 * Why it can't be told just now how that switch is.
 */
globalUnsure?: SteamCloudUnsure, 
/**
 * Why it can't be told just now whether Steam Cloud is on for it. A game
 * Ludonimbus manages is only uploaded then ([`Recheck::CantTell`]).
 */
unsure?: SteamCloudUnsure, steamRunning: boolean, 
/**
 * Whether its launch options still go through the wrapper; `None` when
 * they aren't meant to.
 */
wrapper: SteamWrapperHealth | null, 
/**
 * A Steam plugin connected to this program can change Steam's settings
 * of the game: what it can do. `None` without one (or an older plugin).
 */
plugin: SteamPluginCaps | null, };
