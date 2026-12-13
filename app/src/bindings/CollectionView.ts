// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * One collection, as the library's menu and the settings show it.
 */
export type CollectionView = { 
/**
 * What it is called (★ Favorites: empty, the interface names it).
 */
name: string, 
/**
 * In Steam, wherever the Steam plugin runs.
 */
steam: boolean, 
/**
 * Not shown in the library.
 */
hidden: boolean, };
