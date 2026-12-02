// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

export type InSteam = { account: string, appid: number, 
/**
 * It starts another file than this installed AppImage (an older
 * download, see handheld::own_shortcut_stale): adding it again points
 * it here.
 */
stale: boolean, };
