// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { AutoBlock } from "./AutoBlock";

/**
 * Online auto-sync of a game's save line, as its page shows it.
 */
export type AutoView = { 
/**
 * On for its line (whichever device turned it on).
 */
on: boolean, blocked: AutoBlock | null, };
