// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What the device that made a snapshot looked for ([`scanned`]), as
 * wildcards of the snapshot's own paths (`root/…`, the way save locations
 * are written): a folder is all that is in it. A file it would not have
 * found is one that device doesn't sync, not one that was deleted there,
 * and a restore leaves it ([`write_files`]).
 */
export type Scanned = { 
/**
 * The save locations it looked in.
 */
saves: Array<string>, 
/**
 * What it leaves out of them.
 */
exclude?: Array<string>, };
