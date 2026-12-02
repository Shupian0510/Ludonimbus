// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * A save slot of the target (an Xbox container's file, or a save file
 * there), for the user to pick.
 */
export type MigrationSlot = { id: string, 
/**
 * What it is called: the slot's name, or the file's path.
 */
name: string, class: string | null, size: number, };
