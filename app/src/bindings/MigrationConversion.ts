// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * A save converted between two formats of a game's rule.
 */
export type MigrationConversion = { 
/**
 * The formats, as the interface names them.
 */
from: string, to: string, 
/**
 * Parts of the save the target's format has no place for: they stay
 * behind.
 */
dropped: Array<string>, };
