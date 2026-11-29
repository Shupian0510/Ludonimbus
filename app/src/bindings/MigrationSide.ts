// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * One side of a migration, as its card shows it.
 */
export type MigrationSide = { 
/**
 * What the version is called: "Steam 版", "Xbox 版"…
 */
name: string, 
/**
 * The device the saves are on (a save version: the device that made it).
 */
device: string, 
/**
 * When the saves were made (the newest file).
 */
at: string | null, size: number, 
/**
 * Files, or an Xbox version's save slots.
 */
files: number, 
/**
 * The saves on this PC now (not a version in the cloud).
 */
local: boolean, };
