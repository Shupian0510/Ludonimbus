// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Who syncs a game Steam installed now, and when nobody does, why. Worked
 * out in one place ([`syncs`]): the window and the panels say this and
 * nothing else, and a sync does the same ([`recheck`]).
 */
export type SteamGameSyncs = "ludonimbus" | "uploadsOnly" | "steamCloud" | "steamCloudAgain" | "unsure" | "halfway" | "stopped" | "off" | "noCloud";
