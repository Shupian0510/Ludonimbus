// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

export type MigrationFailure = { reason: string, 
/**
 * The file it failed at, where one did.
 */
file: string | null, 
/**
 * The target's saves are as they were.
 */
unchanged: boolean, };
