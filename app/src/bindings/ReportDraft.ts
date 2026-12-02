// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { ReportKind } from "./ReportKind";
import type { ReportSave } from "./ReportSave";

/**
 * A report before it is sent: the user edits the title and body.
 */
export type ReportDraft = { kind: ReportKind, title: string, body: string, 
/**
 * The game's saves (a report about a game), to attach if the user wants.
 */
saves: Array<ReportSave>, 
/**
 * A relay is built in: "send to the developer" works.
 */
canSend: boolean, };
