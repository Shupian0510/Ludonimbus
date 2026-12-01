// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * Versions made before game backups left emulators and firmware out
 * ([`gamebackup::legacy_versions`]).
 */
export type BackupLegacy = { versions: Array<string>, 
/**
 * About how much their emulator and firmware take (stored once, so the most of one version).
 */
bytes: number, 
/**
 * A newer version without them is there: deleting the old ones keeps a backup of the game.
 */
canDelete: boolean, };
