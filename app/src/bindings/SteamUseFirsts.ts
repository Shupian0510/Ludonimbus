// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { SteamUseFirst } from "./SteamUseFirst";

/**
 * [`First`] for each of the choices. `None`: only whether its entry backs up
 * or syncs by itself is set.
 */
export type SteamUseFirsts = { none: SteamUseFirst | null, backup: SteamUseFirst | null, sync: SteamUseFirst | null, };
