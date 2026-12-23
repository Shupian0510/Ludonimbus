// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * The codes in front of the errors about Steam that a window acts on
 * (`STEAM_RUNNING: …`). The desktop app sends the one an error carries
 * along with its words ([`Code::of`]), so that no window has to look for it
 * in them: they may name a game or a folder called like a code.
 */
export type ErrorCode = "STEAM_RUNNING" | "STEAM_CLOUD_ON" | "STEAM_NOT_SYNCED";
