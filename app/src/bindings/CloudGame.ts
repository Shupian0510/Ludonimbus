// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { PlaytimeFix } from "./PlaytimeFix";

/**
 * Game definition stored in the cloud so other devices can recognise it.
 */
export type CloudGame = { key: string, name: string, 
/**
 * The name its sources know it by, when the user renamed it
 * ([`GameEntry::title`]): other devices match its versions by it.
 */
title?: string | null, adapter: string | null, saves: Array<string>, exclude: Array<string>, waitFor: Array<string>, roots: { [key in string]: string }, ludusaviTitle: string | null, 
/**
 * The library group the user chose, so other devices show the game
 * in the same group.
 */
source?: string | null, 
/**
 * What identifies the game on any platform (`nx:…`, `ludusavi:…`,
 * `xbox:…`, `name:…`), so other devices can tell versions of the same
 * game apart from other games (see [`crate::savelib`]).
 */
ids?: Array<string>, 
/**
 * The user's "same game as" link ([`GameEntry::game`]).
 */
game?: string | null, 
/**
 * The user's corrections to its playtime ([`GameEntry::playtime_fix`]).
 */
playtimeFix?: PlaytimeFix, };
