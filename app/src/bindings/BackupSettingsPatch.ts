// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { BackupExternal } from "./BackupExternal";
import type { PartKind } from "./PartKind";

export type BackupSettingsPatch = { 
/**
 * `""` = back to the game's folder.
 */
root?: string, exclude?: Array<string>, 
/**
 * 0 = keep all.
 */
keep?: number, skip?: Array<PartKind>, extraContent?: Array<string>, withProgram?: boolean, 
/**
 * Every file kept outside the chunks (replaces what was there).
 */
external?: { [key in string]: BackupExternal }, legacyDismissed?: boolean, };
