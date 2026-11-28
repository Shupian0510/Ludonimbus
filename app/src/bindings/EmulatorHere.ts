// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * An emulator on this device, for adding its games one by one.
 */
export type EmulatorHere = { 
/**
 * Its rule.
 */
key: string, name: string, 
/**
 * What it emulates ("Switch 模拟器").
 */
platform: string | null, 
/**
 * Its program, when it was found (a Steam shortcut, a game in the
 * library, a drive's games folder).
 */
exe: string | null, 
/**
 * The games with saves in its data folder.
 */
games: number, 
/**
 * Its own icon (filled in by the app).
 */
logo: string | null, };
