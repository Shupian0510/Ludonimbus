// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { BackupAttachment } from "./BackupAttachment";
import type { BackupSource } from "./BackupSource";

/**
 * A big file of a restore.
 */
export type BackupRestoreFile = { 
/**
 * Its place in the backup: the key in [`Targets::provided`] and [`Targets::from_cloud`].
 */
logical: string, name: string, size: number, 
/**
 * Where it comes from when the user chooses no copy.
 */
source: BackupSource, 
/**
 * Where it was in the cloud, when the backup pointed there.
 */
cloud: string | null, attachment: BackupAttachment | null, };
