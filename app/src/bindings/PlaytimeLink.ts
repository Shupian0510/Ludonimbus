// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * A title of a platform the user counts for a game: a Steam app id, a
 * console title id or disc id, an Epic app name, an Xbox title id.
 */
export type PlaytimeLink = { 
/**
 * Who counts it: `steam`, `epic`, `xbox`, an emulator rule.
 */
source: string, title: string, };
