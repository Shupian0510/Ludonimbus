// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { CloudKind } from "./CloudKind";

export type CloudView = { 
/**
 * Which cloud this is ([`cloud::fingerprint`]): another one by the time
 * 「全部同步」 comes to a game ends it.
 */
id: string, kind: CloudKind, label: string | null, error: string | null, };
