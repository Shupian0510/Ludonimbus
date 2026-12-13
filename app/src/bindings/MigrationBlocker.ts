// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What stops the migration, until it is dealt with.
 */
export type MigrationBlocker = { "kind": "running", name: string, process: string, } | { "kind": "xboxApp", process: string, } | { "kind": "syncing", name: string, } | { "kind": "needsFolder", name: string, } | { "kind": "noSlots", name: string, } | { "kind": "needsSave", name: string, } | { "kind": "pick", count: number, } | { "kind": "noRule", from: string, to: string, } | { "kind": "unconvertible", reason: string, } | { "kind": "nothing" };
