// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * How the rules stand.
 */
export type RulesStatus = { 
/**
 * When the rules in use were last changed (seconds since 1970); 0 when
 * not known.
 */
version: number, 
/**
 * New ones were taken just now.
 */
updated: boolean, };
