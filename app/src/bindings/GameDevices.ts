// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { DeviceHas } from "./DeviceHas";
import type { PlatformMark } from "./PlatformMark";

export type GameDevices = { devices: Array<DeviceHas>, platforms: { [key in string]: PlatformMark }, };
