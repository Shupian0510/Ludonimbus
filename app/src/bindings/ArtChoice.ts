// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { ArtBy } from "./ArtBy";

/**
 * What the artwork picker says about the image of one kind a game shows.
 */
export type ArtChoice = { kind: string, 
/**
 * `None`: the game shows nothing of this kind.
 */
by: ArtBy | null, 
/**
 * When the user chose it.
 */
at: string | null, 
/**
 * The device it was chosen on (empty: this one, or not known).
 */
device: string, 
/**
 * Where it came from: a SteamGridDB image's address, `steam`, `file`, `cloud`.
 */
source: string | null, };
