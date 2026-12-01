// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { BackupExternal } from "./BackupExternal";
import type { BackupJob } from "./BackupJob";
import type { BackupLegacy } from "./BackupLegacy";
import type { PartKind } from "./PartKind";
import type { PendingRestore } from "./PendingRestore";
import type { RestoreDefaults } from "./RestoreDefaults";
import type { VersionSummary } from "./VersionSummary";

export type BackupInfo = { hasCloud: boolean, cloudKind: string, 
/**
 * Baidu Netdisk / Quark: works but slow (show the warning).
 */
slow: boolean, 
/**
 * The program's folder (or the whole folder) on this PC.
 */
root: string | null, rootExists: boolean, rootCustom: boolean, exeMissing: boolean, 
/**
 * Newest first.
 */
versions: Array<VersionSummary>, 
/**
 * About how much this game's backups take in the cloud.
 */
storedBytes: number, 
/**
 * Versions kept after a backup; 0 = all.
 */
keep: number, 
/**
 * The user's own exclude patterns.
 */
exclude: Array<string>, defaultExclude: Array<string>, skip: Array<PartKind>, extraContent: Array<string>, 
/**
 * The game's rule describes its parts (emulators, recompilations);
 * otherwise the whole folder is backed up.
 */
byParts: boolean, 
/**
 * Why the game's files aren't backed up (a store installed it); none
 * for third-party games.
 */
notEligible: string | null, 
/**
 * A recompilation: its program is a part the user can add.
 */
programOptional: boolean, 
/**
 * The user added it.
 */
withProgram: boolean, 
/**
 * Files kept outside the chunks, by their place in the backup.
 */
external: { [key in string]: BackupExternal }, 
/**
 * Why game files already in this cloud can't be used (none: they can).
 */
outsideUnsupported: string | null, 
/**
 * Old versions that still have an emulator or firmware in them, until
 * the user closes the line about them.
 */
legacy: BackupLegacy | null, job: BackupJob | null, pendingRestore: PendingRestore | null, restore: RestoreDefaults | null, 
/**
 * Problem reaching the cloud (the local part is still filled in).
 */
error: string | null, };
