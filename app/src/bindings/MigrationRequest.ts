// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { MigrationPick } from "./MigrationPick";
import type { MigrationSource } from "./MigrationSource";

/**
 * One migration: from where, to which version, and the user's choices.
 */
export type MigrationRequest = { from: MigrationSource, target: string, 
/**
 * The target folder, chosen by the user (plain files only).
 */
base: string | null, picks: Array<MigrationPick>, };
