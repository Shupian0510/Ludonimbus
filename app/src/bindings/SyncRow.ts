// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SyncDevice } from "./SyncDevice";
import type { SyncVersion } from "./SyncVersion";
import type { SyncWith } from "./SyncWith";

/**
 * What a game page's 「同步」 row shows ([`row`]).
 */
export type SyncRow = { with: SyncWith, 
/**
 * With [`With::Few`]: the line is the one this device kept to itself,
 * and the others came to it. They can leave it; this one can only go
 * back to everyone.
 */
followed: boolean, 
/**
 * The other devices with this version of the game: those sync with each
 * other by themselves.
 */
devices: Array<SyncDevice>, 
/**
 * The game's other versions.
 */
versions: Array<SyncVersion>, };
