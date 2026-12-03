// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

/**
 * What a batch did for one game.
 */
export type SteamCloudDone = { appid: number, 
/**
 * Its library entry, when there is one.
 */
key: string | null, error: string | null, 
/**
 * It wasn't added because nothing knows where its saves are: the user
 * can say where ([`found`]).
 */
savesUnknown: boolean, };
