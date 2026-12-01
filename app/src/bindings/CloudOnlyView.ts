// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { ArtView } from "./ArtView";
import type { DeviceHas } from "./DeviceHas";
import type { GameSource } from "./GameSource";
import type { LastPlayed } from "./LastPlayed";
import type { PlaytimeSummary } from "./PlaytimeSummary";
import type { SaveFormat } from "./SaveFormat";

/**
 * A game the cloud has but this PC doesn't: shown grey in the library.
 */
export type CloudOnlyView = { key: string, name: string, adapter: string | null, adapterName: string | null, platform: string | null, ludusaviTitle: string | null, saves: Array<string>, source: GameSource, 
/**
 * The game platform its saves were made on (`steam`, `epic`, `gog`,
 * `xbox`), when its save lines say: as [`GameView`]'s.
 */
installedBy: string | null, 
/**
 * What its saves are (as [`GameView`]'s): a version on this PC of the
 * same kind has them already, nothing to convert.
 */
format: SaveFormat, 
/**
 * Artwork downloaded from the cloud (see `artsync`).
 */
art: ArtView, 
/**
 * The game's playtime, from this PC's copy of the other devices'.
 */
playtime: PlaytimeSummary, family: string, link: string | null, shelves?: Array<string>, 
/**
 * When this version was last played on another device, from the
 * sessions this PC has a copy of ([`lastplayed`]).
 */
lastPlayed: LastPlayed | null, 
/**
 * The version of its game being played now (see [`GameView`]): only
 * when no version of the game is on this PC.
 */
current: boolean, 
/**
 * The other devices that have it, in their library or installed there
 * ([`presence`]).
 */
devices: Array<DeviceHas>, };
