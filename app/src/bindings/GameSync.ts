// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { PlatformMark } from "./PlatformMark";
import type { SyncRow } from "./SyncRow";

/**
 * A game page's 「同步」 row, with how to show the programs the versions run
 * in.
 */
export type GameSync = { row: SyncRow, 
/**
 * What this version runs on ([`sync::platform`]).
 */
platform: string, platforms: { [key in string]: PlatformMark }, };
