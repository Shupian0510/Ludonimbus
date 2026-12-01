// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { EpicAccount } from "./EpicAccount";

/**
 * The Epic account as Settings shows it.
 */
export type EpicStatus = { account: EpicAccount | null, 
/**
 * When the play time was read last.
 */
fetchedAt: string | null, 
/**
 * Games Epic counted play time for.
 */
games: number, 
/**
 * Of the library's games the Epic Games Launcher installed, the ones
 * with Epic's play time.
 */
inLibrary: number, };
