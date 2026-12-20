// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { ErrorCode } from "./ErrorCode";

/**
 * What a command that failed sends the window: its words (every message it
 * is made of, the outer one first) and, for an error about Steam a window
 * acts on, its code ([`steamcloud::Code`]). A window decides by the code,
 * never by the words: they may name a game or a folder called like a code.
 */
export type CommandError = { message: string, code?: ErrorCode, };
