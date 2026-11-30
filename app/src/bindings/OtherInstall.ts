// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SaveFormat } from "./SaveFormat";

/**
 * A version of a game installed on this PC that isn't in the library.
 */
export type OtherInstall = { 
/**
 * `steam:<app id>`, else the platform scan's id (`xbox:<folder>`,
 * `epic:<app name>`…).
 */
id: string, name: string, 
/**
 * The platform that installed it (`steam`, `xbox`, `epic`, `gog`…).
 */
store: string, 
/**
 * That platform's name (`Epic Games`).
 */
storeName: string, 
/**
 * Its store's logo.
 */
logo: string | null, 
/**
 * A version of the game asked about.
 */
same: boolean, 
/**
 * The game it is a version of (its family, as `GameView.family`), when
 * one in the library or the cloud shares an id with it.
 */
family: string | null, 
/**
 * Its group: the family, else shared with the other installs it shares
 * an id with (「存档转换」 lists a group of two or more).
 */
group: string, 
/**
 * What its saves are, as `GameView.format`.
 */
format: SaveFormat, };
