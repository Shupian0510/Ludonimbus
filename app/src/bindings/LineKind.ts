// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Whose save line a game follows on this device, as far as other devices
 * are concerned: what making a version current here does to them (it
 * becomes that line's newest version, docs/archive/plan-v2.md, section 9).
 */
export type LineKind = "shared" | "own" | "follow";
