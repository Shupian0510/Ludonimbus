// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Steam shows clearly less time for a game's shortcut on this PC than it
 * had counted: it zeroed or lost the count (seen 2026-11-30, cause unknown).
 */
export type SteamPlaytimeGap = { 
/**
 * Minutes in Steam's file now.
 */
steamMinutes: number, 
/**
 * Minutes Steam had counted as far as Ludonimbus knows: the most it
 * was seen to show, and the sessions started from Steam since.
 */
expectedMinutes: number, };
