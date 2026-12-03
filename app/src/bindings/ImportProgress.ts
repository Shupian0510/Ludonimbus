// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { ImportStep } from "./ImportStep";

export type ImportProgress = { 
/**
 * The game's key in the cloud.
 */
key: string, 
/**
 * Its key in the library, once it was added.
 */
added: string | null, step: ImportStep, };
