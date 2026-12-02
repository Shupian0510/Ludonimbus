// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What a batch over a game's versions did (the saves tab's 「选择」): how
 * many it changed, how many it couldn't, and why the first of those couldn't.
 */
export type BatchResult = { done: number, refused: number, reason: string | null, };
