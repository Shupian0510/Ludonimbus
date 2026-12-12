// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { FixedBy } from "./FixedBy";
import type { SaveFolder } from "./SaveFolder";

export type SaveFolders = { 
/**
 * Those with the most files first.
 */
folders: Array<SaveFolder>, fixedBy: FixedBy | null, 
/**
 * The folders are the user's own list, and there are locations from a
 * rule or Ludusavi's database to go back to ([`reset`]).
 */
canReset: boolean, };
