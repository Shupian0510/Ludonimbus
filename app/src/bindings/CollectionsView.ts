// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { CollectionView } from "./CollectionView";

/**
 * The library's collections and what is chosen for them.
 */
export type CollectionsView = { 
/**
 * The one in Steam that holds every game of the library.
 */
library: CollectionView, 
/**
 * ★ Favorites.
 */
favorite: CollectionView, 
/**
 * The user's own, also the ones with no game in them.
 */
list: Array<CollectionView>, };
