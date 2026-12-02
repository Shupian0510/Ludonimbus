// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { MigrationFailure } from "./MigrationFailure";
import type { MigrationLeft } from "./MigrationLeft";
import type { Outcome } from "./Outcome";
import type { TransferItem } from "./TransferItem";

/**
 * What a migration did.
 */
export type MigrationReport = { 
/**
 * What the target's new version is (`None` when it failed).
 */
outcome: Outcome | null, 
/**
 * The files written, where.
 */
moved: Array<TransferItem>, 
/**
 * The files that stayed behind, and why.
 */
left: Array<MigrationLeft>, failed: MigrationFailure | null, 
/**
 * It can be taken back ([`sync::undo`] of the target).
 */
undo: boolean, 
/**
 * Written into a version outside the library: what it had before is
 * kept on this PC under this id ([`keephere::undo`] takes it back).
 */
kept: string | null, };
