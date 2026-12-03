// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * How far a game is.
 */
export type ImportStep = { "kind": "waiting" } | { "kind": "checking" } | { "kind": "downloading", done: number, total: number, } | { "kind": "applying" } | { "kind": "taken" } | { "kind": "same" } | { "kind": "ahead" } | { "kind": "compare" } | { "kind": "added" } | { "kind": "failed", message: string, };
