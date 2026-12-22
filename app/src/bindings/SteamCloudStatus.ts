// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudLeaving } from "./SteamCloudLeaving";
import type { SteamCloudNow } from "./SteamCloudNow";
import type { SteamCloudShown } from "./SteamCloudShown";
import type { SteamCloudState } from "./SteamCloudState";
import type { SteamPluginCaps } from "./SteamPluginCaps";
import type { SteamUseFirsts } from "./SteamUseFirsts";
import type { SteamWrapperHealth } from "./SteamWrapperHealth";

/**
 * How a game Steam installed stands with Steam and Ludonimbus.
 */
export type SteamCloudStatus = { mode: SteamCloudState, shown: SteamCloudShown, first: SteamUseFirsts, 
/**
 * Steam is done with its last sync of the game with Steam Cloud, which
 * taking it over waits for ([`take_over`]). `None`: it isn't waited for,
 * Steam Cloud doesn't keep the game's saves.
 */
synced: boolean | null, 
/**
 * The account's Steam Cloud switch for every game: on, off or
 * [`Cloud::Unsure`].
 */
account: SteamCloudNow, 
/**
 * Giving the game back to Steam Cloud has the Steam plugin turn its
 * switch on: the user is asked first.
 */
turnsOn: boolean, leaving: SteamCloudLeaving, steamRunning: boolean, 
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
