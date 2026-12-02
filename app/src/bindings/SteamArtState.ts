// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * The game and Steam, for the artwork picker.
 */
export type SteamArtState = { 
/**
 * The kinds of artwork that go into Steam for this game: none when it
 * isn't in Steam here; the icon only for a shortcut.
 */
kinds: Array<string>, 
/**
 * The kinds whose image in Steam Ludonimbus replaced, where Steam's
 * own can be put back ([`restore`]).
 */
restorable: Array<string>, };
