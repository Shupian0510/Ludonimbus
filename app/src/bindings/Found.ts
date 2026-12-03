// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).

export type Found = { 
/**
 * Unique within one scan, e.g. `steam:123:4000000000`.
 */
id: string, name: string, 
/**
 * `steam` (a non-Steam shortcut), a platform that installed it (`epic`,
 * `gog`, `xbox`, `ea`, `ubisoft`, `rockstar`, `amazon`, `battlenet`),
 * `recomplauncher`, `emulator` (saves in an emulator's data folder),
 * `ludusavi` or `folder`.
 */
source: "steam" | "epic" | "gog" | "xbox" | "ea" | "ubisoft" | "rockstar" | "amazon" | "battlenet" | "recomplauncher" | "emulator" | "ludusavi" | "folder", 
/**
 * The game platform it belongs to ([`crate::stores::PLATFORMS`]): the
 * one that installed it, or, for saves of a game that isn't installed
 * ([`Found::not_installed`]), the one it was played on, when that is
 * known. `None`: a game of no platform (a folder's, an emulator's…).
 */
platform?: "steam" | "xbox" | "epic" | "gog" | "ea" | "ubisoft" | "rockstar" | "amazon" | "battlenet", 
/**
 * Its id on that platform (a Steam app id, an Epic app name…).
 */
platformId?: string, 
/**
 * Saves only: the game they belong to isn't installed on this device
 * (an uninstalled game left them behind).
 */
notInstalled: boolean, 
/**
 * How its platform starts it, when that is a link (`uplay://launch/…`).
 */
launchUri?: string, exe: string | null, install: string | null, args: string, steamAccount: string | null, steamAppid: number | null, adapter: string | null, adapterName: string | null, 
/**
 * Save patterns the scan worked out: one emulator game's saves, or a
 * save folder picked in RecompLauncher (empty: the rule's or unknown).
 */
saves: Array<string>, ludusaviTitle: string | null, 
/**
 * Save files found on this PC (0 when unknown).
 */
saveFiles: number, saveBytes: number, saveSample: Array<string>, 
/**
 * Steam Cloud already keeps these saves in sync.
 */
steamCloud: boolean, 
/**
 * A store game installed through Steam.
 */
storeGame: boolean, 
/**
 * Its app id in Steam, when it is known which installed game it is:
 * such a game is added as one Steam installed ([`crate::steamcloud`]).
 */
storeAppid: number | null, 
/**
 * Key of the library entry for this game, when already added.
 */
addedKey: string | null, 
/**
 * Saves only in the registry (not supported yet).
 */
registryOnly: boolean, 
/**
 * Where the install was found for a game known by its saves ("epic",
 * "gog", "xbox", "registry", "folder").
 */
installStore: string | null, 
/**
 * Normalized name for matching results from different sources.
 */
matchKey: string, 
/**
 * The emulator a game of an emulator runs in (its name), when the saves
 * are this game's own.
 */
emulator?: string, 
/**
 * An emulator itself, all its games' saves at once: no version of one
 * game (「存档转换」 doesn't offer it).
 */
wholeEmulator: boolean, 
/**
 * The icon of the program it runs on (an emulator's, its platform's),
 * filled in by the app.
 */
logo?: string, 
/**
 * The game's own icon (its program's, the one Steam keeps), filled in
 * by the app.
 */
icon?: string, 
/**
 * The key it was managed under on this device before: its Steam
 * shortcut still goes through Ludonimbus, and the library doesn't have
 * it any more ([`wrapped`]). Added again, it keeps that key.
 */
wrappedKey?: string, 
/**
 * The cloud's game whose saves it continued under that key, when that
 * one has another key (an emulator's game on the Switch's own card).
 */
record?: string, };
