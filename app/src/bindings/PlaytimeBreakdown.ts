// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { PlaytimeClock } from "./PlaytimeClock";
import type { PlaytimeDevice } from "./PlaytimeDevice";

/**
 * A game's playtime as the playtime panel shows it: every clock read for
 * it (the ones not counted too), Ludonimbus's own time, the devices, and
 * the total that counts.
 */
export type PlaytimeBreakdown = { totalSecs: number, clocks: Array<PlaytimeClock>, 
/**
 * Sessions Ludonimbus recorded that no counted clock counts.
 */
trackedSecs: number, devices: Array<PlaytimeDevice>, };
