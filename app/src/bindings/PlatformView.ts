// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * A game platform as "Add game" shows it: its name, its program and that
 * program's icon when it is on this device, and the folders its games are
 * read from besides its own records.
 */
export type PlatformView = { key: string, name: string, logo: string | null, 
/**
 * Its own program, when it is on this device.
 */
client: string | null, 
/**
 * Folders chosen for it ([`config::AppConfig::platform_dirs`]).
 */
dirs: Array<string>, };
