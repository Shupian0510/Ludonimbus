// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { PlaytimeDevice } from "./PlaytimeDevice";
import type { PlaytimeSource } from "./PlaytimeSource";

/**
 * A game's playtime as the app shows it: over all its versions and
 * devices, and where it comes from.
 */
export type PlaytimeSummary = { totalSecs: number, lastPlayed: string | null, devices: Array<PlaytimeDevice>, 
/**
 * The total by where it comes from, most first: they add up to it.
 */
sources?: Array<PlaytimeSource>, };
