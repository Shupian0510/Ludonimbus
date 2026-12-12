// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * A folder here that holds saves of a game.
 */
export type SaveFolder = { path: string, 
/**
 * It is there. One that isn't is listed when the user wrote it, or
 * when saves of the version this device is at belong in it.
 */
exists: boolean, 
/**
 * The save files a scan finds in it.
 */
files: number, size: number, };
