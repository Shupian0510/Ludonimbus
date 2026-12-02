// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Outcome of adding an emulator's games.
 */
export type Added = { 
/**
 * The emulator's entry.
 */
entry: string, 
/**
 * Library keys of the games added (or already there).
 */
games: Array<string>, 
/**
 * Games that couldn't be added: name, why.
 */
failed: Array<[string, string]>, };
