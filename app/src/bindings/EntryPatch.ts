// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * A change to an entry.
 */
export type EntryPatch = { 
/**
 * A new program: all its games move to it.
 */
exe?: string, gameDirs?: Array<string>, autoAdd?: boolean, ignored?: Array<string>, };
