// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { PlaytimeLink } from "./PlaytimeLink";

/**
 * Corrections to a game's playtime ([`GameEntry::playtime_fix`]).
 */
export type PlaytimeFix = { 
/**
 * Clocks not counted, by their id: `source|scope|title`, the scope being
 * the account a count is kept for, or `@<device id>` for a device's own
 * ([`crate::playtime`]).
 */
excluded: Array<string>, 
/**
 * Titles of a platform counted for the game too.
 */
linked: Array<PlaytimeLink>, 
/**
 * When it was last changed: the newest of the devices' wins.
 */
at: string | null, };
