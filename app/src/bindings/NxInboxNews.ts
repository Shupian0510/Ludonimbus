// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * The Switches' inboxes for the window (the `nx-inbox` event): backups
 * waiting to be taken in (the library's notice while there are), being
 * taken in, and what came of it (a toast).
 */
export type NxInboxNews = { 
/**
 * The Switch's name, when one Switch has them all.
 */
device: string | null, 
/**
 * Backups still waiting.
 */
waiting: number, 
/**
 * They are being taken in now.
 */
taking: boolean, 
/**
 * Taken in, and refused (said on the Switch), by the run that just ended.
 */
taken: number, refused: number, 
/**
 * Why the run failed.
 */
error: string | null, };
