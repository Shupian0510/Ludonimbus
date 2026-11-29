// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Where part of a game's total comes from.
 */
export type PlaytimeSource = { 
/**
 * A platform's own clock (`steam`, `ryujinx`, `cemu`), or `ludonimbus`:
 * sessions Ludonimbus recorded that no clock counts.
 */
source: string, 
/**
 * The platform's name (`Steam`, `Ryujinx`); empty for `ludonimbus`.
 */
name: string, secs: number, };
