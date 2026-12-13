// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SaveFormat } from "./SaveFormat";

/**
 * The saves a player of a Switch has of a game.
 */
export type PlayerSaves = { 
/**
 * The line key: what names them as a source.
 */
key: string, 
/**
 * The game, as its card calls it.
 */
name: string, 
/**
 * The player, as the line is called: "Switch · Ann".
 */
player: string, 
/**
 * The game in the library they are of (its family, as
 * `GameView.family`).
 */
family: string, 
/**
 * What the saves are, as `GameView.format`.
 */
format: SaveFormat, 
/**
 * The version they are in the 「同步」 row (`SyncVersion.id`).
 */
version: string, 
/**
 * The game in the library that stands for the Switch and has no saves
 * of its own, only its players': they are listed instead of it.
 */
insteadOf: string | null, };
