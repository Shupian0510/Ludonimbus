// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { PadButton } from "./PadButton";
import type { PadKind } from "./PadKind";

/**
 * What a controller did: the `pad` event's payload. `dev` tells the
 * controllers apart (numbered as they are found), so one let go while
 * another holds the same button doesn't let it go.
 */
export type Pad = { dev: number, b: PadButton, down: boolean, kind: PadKind, } | { dev: number, scroll: number, };
