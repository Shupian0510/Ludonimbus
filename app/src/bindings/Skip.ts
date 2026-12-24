// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamCloudUnsure } from "./SteamCloudUnsure";

/**
 * Why a sync nobody chose left a newer version in the cloud instead of
 * writing it into the saves here ([`Outcome::Skipped`]). The user can
 * still take it; the app says first what this reason means for it.
 */
export type Skip = { "kind": "steamCloud" } | { "kind": "steamCloudUnsure", why: SteamCloudUnsure, } | { "kind": "xboxContainers" } | { "kind": "tooNew", version: string, } | { "kind": "notByItself" } | { "kind": "savesMissing", unsure: SteamCloudUnsure | null, };
