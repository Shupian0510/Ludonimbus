// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * One emulator on this device.
 */
export type EmulatorEntry = { 
/**
 * The rule's key, or `<key>-2`… for another install of the same emulator.
 */
id: string, 
/**
 * Its rule in `adapters/emulators.yaml`.
 */
adapter: string, exe: string, 
/**
 * The folder it is installed in.
 */
install: string, 
/**
 * More folders with its games, besides the ones its own settings name.
 */
gameDirs: Array<string>, 
/**
 * Games that get saves later are added to the library by themselves.
 */
autoAdd: boolean, 
/**
 * Games the user doesn't want offered again ([`EmuTitle::key`]).
 */
ignored: Array<string>, addedAt: string, };
