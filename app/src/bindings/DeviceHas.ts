// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * A device that has a game, as a page shows it.
 */
export type DeviceHas = { 
/**
 * The device's name.
 */
device: string, 
/**
 * What kind of device it is; empty when its file doesn't say.
 */
kind: string, 
/**
 * What the game runs on there ([`crate::sync::platform`]).
 */
platform: string, 
/**
 * In the library there. `false`: installed there, not added.
 */
added: boolean, };
