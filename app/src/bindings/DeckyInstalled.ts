// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

export type DeckyInstalled = { 
/**
 * How it went in: "direct" (DroidDeck: straight into its Decky),
 * "loader" (Decky Loader installed it: done), "terminal" (a terminal
 * opened, where the user goes on).
 */
how: "direct" | "loader" | "terminal", 
/**
 * The background service was set up just now, and whether it keeps
 * running after logging out (see service::install).
 */
lingering: boolean | null, };
