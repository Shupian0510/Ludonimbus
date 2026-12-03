// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { Found } from "./Found";

/**
 * A game to bring here.
 */
export type ImportItem = { 
/**
 * Its key in the cloud.
 */
key: string, 
/**
 * The game of this device it is ([`Found`], the scan's). `None`: only
 * its saves are here, or come here.
 */
found: Found | null, 
/**
 * The program the user picked for it.
 */
exe: string | null, };
