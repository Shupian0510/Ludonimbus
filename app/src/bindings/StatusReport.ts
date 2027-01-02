// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SnapshotSummary } from "./SnapshotSummary";
import type { Status } from "./Status";
import type { WhoChanged } from "./WhoChanged";

export type StatusReport = { status: Status, message: string | null, localFiles: number, localSize: number, 
/**
 * The content of the saves here as the line compares them: what a
 * choice the user makes from this report carries ([`Seen::local`]).
 */
localHash: string | null, 
/**
 * When the newest save file here was written; `None` without saves.
 */
localAt?: string, 
/**
 * The cloud's version the comparison is about ([`offered`]): the one
 * 「取回」 takes, the one a conflict sets against the saves here, else
 * the line's newest. What the app shows as the cloud's side, and what
 * a choice made from it carries ([`Seen::cloud`]).
 */
head: SnapshotSummary | null, snapshotCount: number, lastSyncedId: string | null, lastSyncAt: string | null, pending: number, checkedAt: string, 
/**
 * At [`Status::Conflict`]: see [`Outcome::Conflict`].
 */
olderApp?: string, 
/**
 * At [`Status::Conflict`]: see [`Outcome::Conflict`].
 */
whoChanged?: WhoChanged, 
/**
 * The game version that saved `head` on another platform, when that is
 * newer than the one that wrote the saves here and the game's rule says
 * an older game can't load it ([`too_new`]): a sync nobody chose
 * doesn't take it, and the app says so before the user does.
 */
tooNew?: string | null, 
/**
 * The line's newest version is marked as missing a content pack: no
 * device takes it until the pack is back ([`cloud::saves::mark`]), and
 * `status` is worked out without it.
 */
incomplete?: boolean, 
/**
 * The folders here that saves of the game belong in and that aren't
 * there or can't be read, while others of its saves are here
 * ([`snapshot::missing_folders`]): what is missing at
 * [`Status::SavesMissing`].
 */
missing?: Array<string>, };
