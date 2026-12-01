// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * A file of the game big enough to keep outside the chunks.
 */
export type BackupFile = { 
/**
 * Its place in the backup: the key of [`gamebackup::GameSettings::external`].
 */
logical: string, path: string, size: number, };
