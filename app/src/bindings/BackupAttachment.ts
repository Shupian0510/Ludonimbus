// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * An attachment, stored like a chunk (`gamebackup/chunks/<id>`).
 */
export type BackupAttachment = { 
/**
 * BLAKE3 of its content: the chunk's name.
 */
id: string, 
/**
 * Its file name, as the user had it.
 */
name: string, size: number, };
