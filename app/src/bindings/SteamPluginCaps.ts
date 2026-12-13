// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What a plugin can do in Steam. Plugins before API 7 send only the first two.
 */
export type SteamPluginCaps = { 
/**
 * Read and turn a game's Steam Cloud switch.
 */
cloud: boolean, 
/**
 * Read and set a game's launch options while Steam runs.
 */
launchOptions: boolean, 
/**
 * Set and clear a game's custom artwork while Steam runs
 * (`SetCustomArtworkForApp`, `ClearCustomArtworkForApp`; API 7).
 */
artwork: boolean, 
/**
 * Set a shortcut's icon while Steam runs (`SetShortcutIcon`; API 7).
 */
shortcutIcon: boolean, 
/**
 * Read and change Steam's collections and favourites while Steam runs
 * (`collectionStore`; API 8, [`crate::steamcollections`]).
 */
collections: boolean, 
/**
 * Add a non-Steam shortcut while Steam runs (`AddShortcut`; API 9).
 */
addShortcut: boolean, 
/**
 * Rename a shortcut while Steam runs (`SetShortcutName`; API 10).
 */
shortcutName: boolean, 
/**
 * Leave single collections and ★ Favorites out of Steam (API 13,
 * [`crate::collections`]).
 */
collectionSwitches: boolean, };
