// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { EmuTitle } from "./EmuTitle";

/**
 * What Ludonimbus found at a folder or program the user picked.
 */
export type Probe = { adapter: string, name: string, platform: string | null, exe: string, install: string, 
/**
 * Where it keeps its saves on this device.
 */
data: string | null, 
/**
 * The data folder is inside the program's folder (a portable install).
 */
portable: boolean, 
/**
 * It keeps saves game by game; otherwise only the whole emulator syncs.
 */
perGame: boolean, 
/**
 * The entry this program already has.
 */
existing: string | null, titles: Array<EmuTitle>, };
