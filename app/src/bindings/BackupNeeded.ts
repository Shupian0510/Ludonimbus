// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { BackupAttachment } from "./BackupAttachment";

/**
 * A file only the user can give a restore: kept outside the chunks, not
 * in its place already, and not (or no longer) in the cloud as it was.
 */
export type BackupNeeded = { 
/**
 * Its place in the backup: the key in [`Targets::provided`].
 */
logical: string, name: string, size: number, 
/**
 * BLAKE3 of its content ([`hash_file`]).
 */
hash: string, 
/**
 * Where it was in the cloud, when the backup pointed there.
 */
cloud: string | null, attachment: BackupAttachment | null, };
