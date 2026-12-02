// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

export type SteamView = { account: string, appid: number, enabled: boolean, 
/**
 * Created by Ludonimbus ("Add to Steam"), so it can be removed again.
 */
created: boolean, 
/**
 * The shortcut's name in Steam's file (`None`: not read). While Steam
 * runs it can be older than what the Steam plugin set.
 */
name: string | null, 
/**
 * The name it should have: the game's, with the version when other
 * versions are in the library (`games::steam_name`).
 */
wanted: string, };
