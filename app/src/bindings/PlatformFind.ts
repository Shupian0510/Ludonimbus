// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { PlatformDir } from "./PlatformDir";

/**
 * What "find again" found of a platform.
 */
export type PlatformFind = { 
/**
 * Its own program.
 */
client: string | null, 
/**
 * Its games on this device now, from its records and its folders.
 */
games: number, 
/**
 * The folders found this time (kept from now on).
 */
added: Array<PlatformDir>, };
