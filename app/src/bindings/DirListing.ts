// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { BrowsePlace } from "./BrowsePlace";
import type { DirEntry } from "./DirEntry";

/**
 * What a folder holds, and where else to start.
 */
export type DirListing = { 
/**
 * The folder shown.
 */
path: string, 
/**
 * The folder above it; none at a drive's or the file system's root.
 */
parent: string | null, 
/**
 * Folders first, then the files asked for, each by name.
 */
entries: Array<DirEntry>, 
/**
 * The folder holds more than were listed.
 */
more: boolean, 
/**
 * Where to start: the home folder, the drives, SD cards and USB drives.
 */
places: Array<BrowsePlace>, };
