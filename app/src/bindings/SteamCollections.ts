// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * The library's collections (「收藏夹」) synced with Steam's, both ways, by the
 * Steam plugin ([`crate::steamcollections`]): ★ Favorites with Steam's own,
 * each collection with Steam's of the same name, and one collection in
 * Steam that holds every game of the library.
 */
export type SteamCollections = { enabled: boolean, 
/**
 * The name of the collection in Steam with every game of the library
 * (renamed there, the new name comes back here).
 */
name: string, };
