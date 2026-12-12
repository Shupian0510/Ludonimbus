// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SaveBind } from "./SaveBind";

/**
 * A game's save locations before a change here, to take it back ([`put_back`]).
 */
export type PlacesBefore = { saves: Array<string>, exclude: Array<string>, foldersHere: Array<SaveBind>, };
