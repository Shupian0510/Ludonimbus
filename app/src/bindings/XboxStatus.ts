// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { XboxAccount } from "./XboxAccount";

/**
 * The Xbox account as Settings shows it.
 */
export type XboxStatus = { 
/**
 * This build can sign in (it was built with a Microsoft app).
 */
available: boolean, account: XboxAccount | null, 
/**
 * When the titles were read last.
 */
fetchedAt: string | null, 
/**
 * Games the account played.
 */
titles: number, 
/**
 * Of those, the ones in the library (Xbox app versions).
 */
inLibrary: number, };
