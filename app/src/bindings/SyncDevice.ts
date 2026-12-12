// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Another device with the same version of a game.
 */
export type SyncDevice = { name: string, 
/**
 * What kind of device it is ([`cloud::DeviceInfo::kind`]); empty when
 * its record doesn't say.
 */
kind: string, 
/**
 * It syncs with the others of its version: it keeps no line of its own.
 * With [`With::Few`], it is one of those few.
 */
on: boolean, 
/**
 * The line it keeps to itself: another device can sync with it there.
 */
line?: string, 
/**
 * The game there, when the device is this one: another of its games is
 * that version.
 */
key?: string, };
