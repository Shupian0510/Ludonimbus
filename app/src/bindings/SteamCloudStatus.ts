// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudState } from "./SteamCloudState";
import type { SteamPluginCaps } from "./SteamPluginCaps";
import type { SteamWrapperHealth } from "./SteamWrapperHealth";

/**
 * How a game Steam installed stands with Steam and Ludonimbus.
 */
export type SteamCloudStatus = { mode: SteamCloudState, syncState: string | null, 
/**
 * Steam's last cloud sync of the game left nothing behind.
 */
synchronized: boolean, cloudEnabled: boolean, 
/**
 * Steam Cloud syncs it on this device (not: the game has none). As
 * Steam says (a plugin that still polls, else Steam's files): not
 * whether the game is given back to Steam Cloud
 * ([`StoreStatus::gives_cloud_back`]).
 */
cloudUsed: boolean, 
/**
 * Steam Cloud is off for the game for Ludonimbus's sake, or may be
 * ([`gives_cloud_back`]): Ludonimbus lets go of it only by giving it
 * back to Steam Cloud first. It doesn't stop syncing it otherwise
 * ([`may_stop_syncing`], the same rule), so the window offers the
 * choices that give it back (「备份」「不备份」), whatever shows of
 * Steam Cloud's use ([`StoreStatus::cloud_used`]): Steam's files
 * needn't show that Steam synced the game here (not yet, or written
 * halfway), and the room Steam keeps for its saves goes with its switch,
 * which is off. Not a game without Steam Cloud that was synced from the
 * start: that one stops syncing as it is.
 */
givesCloudBack: boolean, 
/**
 * The account's Steam Cloud switch.
 */
globalEnabled: boolean, steamRunning: boolean, 
/**
 * Whether its launch options still go through the wrapper; `None` when
 * they aren't meant to.
 */
wrapper: SteamWrapperHealth | null, 
/**
 * A Steam plugin connected to this program can change Steam's settings
 * of the game: what it can do. `None` without one (or an older plugin).
 */
plugin: SteamPluginCaps | null, 
/**
 * Steam Cloud is off for the game for Ludonimbus's sake, or may be
 * ([`gives_cloud_back`]), and its switch reads off now, or only
 * Steam's files that can't tell say it is on (from before that, or not
 * readable; no plugin says how it is: it may be off still): it goes on
 * again when the game leaves the library, if a plugin can turn it and
 * it is known to be off for Ludonimbus's sake ([`cloud_back`]). A game
 * backup only like this is a hand-over that went no further.
 */
cloudOffForLudonimbus: boolean, 
/**
 * Of those ([`StoreStatus::cloud_off_for_ludonimbus`]): whether it is
 * off for Ludonimbus's sake can't be told just now
 * ([`cloud_back_due`]), a game it syncs with no note whose Steam
 * settings that would say can't be read (Steam may be writing them).
 * That is looked at again as the game leaves the library
 * ([`cloud_back`]): Steam's settings may be read by then. Still not, it
 * isn't turned on, as the user may have turned it off: they are asked
 * to look ([`CloudBack::Unsure`]).
 */
cloudBackUnsure: boolean, };
