// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What the user chose in their cloud, or on this device.
 */
export type CloudPicked = { 
/**
 * How many files.
 */
picked: number, 
/**
 * The game's files among them, by content: their place in the backup →
 * the copy's place in the cloud.
 */
found: { [key in string]: string }, };
