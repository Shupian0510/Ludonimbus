// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { Skip } from "./Skip";
import type { SnapshotSummary } from "./SnapshotSummary";
import type { WhoChanged } from "./WhoChanged";

export type Outcome = { "kind": "upToDate" } | { "kind": "uploaded", id: string, } | { "kind": "queued", id: string, reason: string, } | { "kind": "pulled", id: string, device: string, createdAt: string, } | { "kind": "conflict", localFiles: number, localSize: number, 
/**
 * The content of the saves here, for the choice ([`Seen::local`]).
 */
localHash: string, 
/**
 * When the newest save file here was written.
 */
localAt: string | null, 
/**
 * The cloud's side of the choice ([`Seen::cloud`]).
 */
cloud: SnapshotSummary, 
/**
 * Asked only because another device made its version with an older
 * Ludonimbus, which doesn't say whether it went on from the saves
 * here: that device's name. It may be up to date by now
 * ([`decide::older_app`]).
 */
olderApp: string | null, 
/**
 * What the user is told of how the two came to differ. Without saves
 * here (`local_files`) only the cloud's can be used.
 */
whoChanged: WhoChanged, } | { "kind": "skipped", why: Skip, cloud: SnapshotSummary, } | { "kind": "changed", cloud: SnapshotSummary | null, local: boolean, } | { "kind": "nothingToSave" } | { "kind": "noCloud" } | { "kind": "offline", message: string, };
