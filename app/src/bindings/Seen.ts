// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What the user saw when they chose between the saves here and the
 * cloud's (a conflict card, 「取回」, the question before launch): the
 * cloud's version they were shown ([`StatusReport::head`], or the one an
 * [`Outcome::Conflict`] names) and the content of the saves here then
 * ([`StatusReport::local_hash`]). A choice that carries it is done only
 * while both still hold; otherwise nothing is written and the sync says
 * so ([`Outcome::Changed`]).
 */
export type Seen = { 
/**
 * The id of the cloud's version shown.
 */
cloud: string, 
/**
 * The content hash of the saves here when they were compared.
 */
local: string, };
