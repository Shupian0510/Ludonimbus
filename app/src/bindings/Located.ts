// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Where a game of the library was found on this device.
 */
export type Located = { 
/**
 * Its program, or its emulator's.
 */
exe: string, 
/**
 * The game file its emulator starts, when it had none or it is gone.
 */
file: string | null, };
