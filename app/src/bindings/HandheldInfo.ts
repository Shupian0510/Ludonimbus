// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { DeckyInfo } from "./DeckyInfo";
import type { HandheldMode } from "./HandheldMode";
import type { InSteam } from "./InSteam";
import type { ServiceState } from "./ServiceState";

export type HandheldInfo = { 
/**
 * The handheld this is, by its firmware ("ROG Ally"…).
 */
device: string | null, 
/**
 * Started from Steam's controller interface right now.
 */
steamGamepadUi: boolean, mode: HandheldMode, 
/**
 * The Steam shortcut to the handheld screen.
 */
inSteam: InSteam | null, 
/**
 * The Xbox full screen experience is on right now.
 */
xboxFse: boolean, 
/**
 * Linux: Decky Loader and Ludonimbus's Decky plugin, which the app
 * carries (none in a build without it).
 */
decky: DeckyInfo | null, 
/**
 * Linux: the background service (core::service).
 */
service: ServiceState, };
