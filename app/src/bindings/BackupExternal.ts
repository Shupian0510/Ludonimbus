// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * How the user wants a game file kept outside the chunks.
 */
export type BackupExternal = { 
/**
 * Its place in the user's cloud, outside Ludonimbus's folder, from the
 * top of the drive (Google Drive: the file's id and its name); `None` =
 * only its hash is kept, and restoring asks for the file.
 */
cloud: string | null, 
/**
 * A small file of the user's that helps get it again (a link, a
 * download description), opened with the system's program when restoring.
 */
attachment: string | null, };
