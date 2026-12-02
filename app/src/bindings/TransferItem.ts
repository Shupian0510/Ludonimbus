// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { MatchBy } from "./MatchBy";

export type TransferItem = { 
/**
 * The source file (relative path).
 */
from: string, 
/**
 * Where it goes: a path on this PC, or the Xbox save slot's name.
 */
to: string, 
/**
 * The slot it goes to, as [`Pick::to`] names it ([`Plan::slots`]);
 * `None` for a file added or copied as it is.
 */
slot: string | null, size: number, 
/**
 * Overwrites a file the target already has.
 */
replaces: boolean, 
/**
 * How it found where it goes.
 */
by: MatchBy, 
/**
 * The Unreal save class it was matched by (`by: class`), short:
 * `Densha_SaveGame_C`.
 */
class: string | null, };
