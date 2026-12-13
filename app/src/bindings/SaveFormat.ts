// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What a version's saves are: which versions can take them, for
 * 「存档转换」 (docs/ui-design.md).
 */
export type SaveFormat = { 
/**
 * The kind of install they are from ([`crate::cloud::upgrade::line_kind`]:
 * `steam`, `xbox`, `pc`, `emu:<rule>`, `recomp:<rule>`, `switch`…). Two
 * versions of one kind are the same version, on two devices say.
 * `None` when it can't be told (see [`cloud_format`]).
 */
kind: string | null, 
/**
 * Their format ([`save_scope`]): versions of one format take each
 * other's saves.
 */
scope: string, 
/**
 * The rule they follow ([`crosssaves`]): versions of other formats
 * that follow it too take them, file for file.
 */
rule: string | null, 
/**
 * The files themselves ([`files_of`]): a version with the same uses
 * them as they are, nothing to convert (the Switch's own saves of a
 * game and Ryujinx's or Eden's).
 */
files: string | null, 
/**
 * The other formats ([`SaveFormat::scope`]) the rule says keep the very
 * same files: a version of one of them takes these as they are, though it
 * keeps them somewhere else (the Switch's, and a recompilation's).
 */
alike?: Array<string>, };
