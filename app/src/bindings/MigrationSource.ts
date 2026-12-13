// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { Found } from "./Found";

/**
 * Where the saves come from.
 */
export type MigrationSource = { 
/**
 * The version (library key), on this PC or only in the cloud, or the
 * saves of a player of a Switch ([`crate::players`]).
 */
key: string, 
/**
 * A save version in the cloud; `None`: the version's saves on this PC
 * now.
 */
snapshot: string | null, 
/**
 * A version installed here that isn't in the library (an id of
 * [`installs::list`]): its saves on this PC now. `key` is then unused.
 */
install?: string, 
/**
 * Another game the scan found that isn't in the library (an emulator's
 * game, a Steam shortcut…, [`installs::found_entry`]): its saves on
 * this PC now. `key` is then unused.
 */
found?: Found, };
