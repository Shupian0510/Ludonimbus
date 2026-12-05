// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Saves of a version from the cloud that have no folder on this device
 * ([`GameState::unplaced`]).
 */
export type Unplaced = { 
/**
 * The folder that holds them, as the version names it (`root/path`).
 */
folder: string, 
/**
 * That folder on the device that made the version, as a path there,
 * when the version says (`D:\Games\X\saves`).
 */
there: string | null, 
/**
 * The name of that device.
 */
device: string, 
/**
 * How many of the version's files are in it.
 */
files: number, };
