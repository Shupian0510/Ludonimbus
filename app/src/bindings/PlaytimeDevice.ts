// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

export type PlaytimeDevice = { device: string, deviceName: string, 
/**
 * What is known to be played there: Ludonimbus's sessions, and the
 * device's own clocks (emulators). A clock kept for an account (Steam)
 * belongs to no device.
 */
secs: number, lastPlayed: string | null, thisDevice: boolean, };
