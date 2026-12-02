// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { EmulatorEntry } from "./EmulatorEntry";

/**
 * An emulator as the library shows it.
 */
export type EmulatorView = { entry: EmulatorEntry, name: string, platform: string | null, exeExists: boolean, data: string | null, portable: boolean, perGame: boolean, 
/**
 * Its games in the library.
 */
games: Array<string>, 
/**
 * The one library entry that syncs the whole emulator, if any.
 */
whole: string | null, 
/**
 * Its own icon (filled in by the app).
 */
logo: string | null, };
