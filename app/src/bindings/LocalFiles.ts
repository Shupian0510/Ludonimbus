// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { LocalFile } from "./LocalFile";

export type LocalFiles = { files: Array<LocalFile>, roots: { [key in string]: string }, 
/**
 * The game file an emulator game starts with (its disc image, ROM…), on this PC.
 */
gameFile: string | null, };
