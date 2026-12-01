// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { NameFrom } from "./NameFrom";

/**
 * A game an emulator knows: one with saves, or a game file in its folders.
 */
export type EmuTitle = { 
/**
 * `<kind>:<id>` (`default:0100A00000000000`, `gc:GALE01`): what tells
 * it apart within the emulator.
 */
key: string, id: string, name: string, nameFrom: NameFrom, 
/**
 * The game file that starts it, when one was found.
 */
file: string | null, 
/**
 * Launch options that start it with that file.
 */
args: string, 
/**
 * It has saves on this device.
 */
hasSaves: boolean, 
/**
 * The library game it already is.
 */
game: string | null, 
/**
 * That library game runs in another emulator of the same console
 * (synced through Ryujinx while this is Eden): its name.
 */
via: string | null, 
/**
 * The user doesn't want it offered.
 */
ignored: boolean, };
