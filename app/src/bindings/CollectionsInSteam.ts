// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { CollectionsWhen } from "./CollectionsWhen";

/**
 * The collections and the Steam here.
 */
export type CollectionsInSteam = { when: CollectionsWhen, 
/**
 * The plugin for the Steam here is the one in Decky, not Millennium's.
 */
decky: boolean, 
/**
 * The ones that are off and in Steam all the same, by name: games that
 * aren't the library's are in them, so they stay.
 */
left: Array<string>, };
