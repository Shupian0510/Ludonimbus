// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudMark } from "./SteamCloudMark";
import type { SteamCloudUse } from "./SteamCloudUse";

/**
 * What the window shows of a game Steam installed. The one place this is
 * worked out ([`shown`]): the game's page ([`StoreStatus`]) and the lists
 * of Steam's games ([`StoreApp`]) show the same.
 */
export type SteamCloudShown = { now: SteamCloudUse, 
/**
 * Steam Cloud's choices are offered (「不备份」「备份」「同步」), else
 * 「不管」 and 「同步」. They are for a game that is Steam Cloud's in
 * Ludonimbus (backup only, whatever its switches say now: 「同步」 takes
 * it over), for one Ludonimbus lets go of only by giving it back
 * ([`StoreStatus::gives_cloud_back`]), and for one whose Steam Cloud is
 * on. Not in the library yet: when adding it makes it backup only.
 */
cloudChoices: boolean, cloud: SteamCloudMark, };
