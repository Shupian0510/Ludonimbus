// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * How many games a device has, from its list of games ([`presence`]).
 */
export type DeviceGames = { id: string, 
/**
 * In its library.
 */
added: number, 
/**
 * Installed there, one of the cloud's games, not added.
 */
installed: number, };
