// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * How Steam took a change of artwork.
 */
export type SteamArtOutcome = { 
/**
 * A Steam plugin set it: Steam shows it now.
 */
live: boolean, 
/**
 * Written to Steam's files while Steam runs (or may run: the Flatpak
 * can't tell): Steam shows it after a restart.
 */
restart: boolean, 
/**
 * A shortcut's icon couldn't change: Steam runs and no plugin can
 * change it. Nothing was changed.
 */
iconWaits: boolean, };
