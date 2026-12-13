// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SyncBlock } from "./SyncBlock";
import type { SyncDevice } from "./SyncDevice";

/**
 * Another version of a game.
 */
export type SyncVersion = { 
/**
 * Names it for [`turn`].
 */
id: string, 
/**
 * What it runs on, as a version of it says ([`sync::platform`]): which
 * program's icon it gets.
 */
platform: string, 
/**
 * The player's name, for the saves on a Switch. Any other version is
 * called what its platform is.
 */
name?: string, 
/**
 * It syncs with this one.
 */
on: boolean, 
/**
 * Its saves are in another format: syncing with it converts them, each
 * time ([`converted`]).
 */
converts: boolean, 
/**
 * The devices that have it.
 */
devices: Array<SyncDevice>, 
/**
 * Why it can't be turned on.
 */
block?: SyncBlock, };
