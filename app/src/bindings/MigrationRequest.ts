// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { Found } from "./Found";
import type { MigrationPick } from "./MigrationPick";
import type { MigrationSource } from "./MigrationSource";

/**
 * One migration: from where, to which version, and the user's choices.
 */
export type MigrationRequest = { from: MigrationSource, target: string, 
/**
 * The target is a version installed here that isn't in the library (an
 * id of [`installs::list`]): `target` is then unused.
 */
targetInstall?: string, 
/**
 * The target is another game the scan found that isn't in the library
 * (see [`From::found`]): `target` is then unused.
 */
targetFound?: Found, 
/**
 * The target folder, chosen by the user (plain files only).
 */
base: string | null, picks: Array<MigrationPick>, 
/**
 * Into an Xbox version: files it has no save slot for go into new slots
 * (experimental; the user asks for it, [`Plan::new_slots`]).
 */
newSlots?: boolean, };
