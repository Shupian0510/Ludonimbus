// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudNow } from "./SteamCloudNow";
import type { SteamCloudUnsure } from "./SteamCloudUnsure";
import type { SteamCloudUse } from "./SteamCloudUse";
import type { SteamGameSyncs } from "./SteamGameSyncs";

/**
 * What is shown of a game Steam installed: worked out in one place
 * ([`shown`]), so that its page ([`StoreStatus`]) and the lists of Steam's
 * games ([`StoreApp`]) show the same.
 */
export type SteamCloudShown = { now: SteamCloudUse, 
/**
 * Steam Cloud's choices are offered (「不备份」「备份」「同步」), else
 * 「不管」 and 「同步」. They are for a game that is Steam Cloud's in
 * Ludonimbus (backup only, whatever its switches say now: 「同步」 takes
 * it over), for one Ludonimbus lets go of only by giving it back
 * ([`due`]), and for one whose Steam Cloud is on. Not in the library
 * yet: when adding it makes it backup only.
 */
cloudChoices: boolean, cloud: SteamCloudNow, 
/**
 * [`Cloud::Off`] by the account's switch for every game (the game's own
 * may be off too): that one is elsewhere in Steam.
 */
allOff: boolean, 
/**
 * Why it can't be told, for [`Cloud::Unsure`].
 */
unsure: SteamCloudUnsure | null, syncs: SteamGameSyncs, 
/**
 * Saves written here from elsewhere may have Steam ask at its next sync
 * which to keep, and the user is told beforehand: Steam Cloud is on, or
 * may be. So it may of any game that is Steam Cloud's in Ludonimbus: when
 * the user turned it on again, Steam's files don't say so yet.
 */
mayAsk: boolean, };
