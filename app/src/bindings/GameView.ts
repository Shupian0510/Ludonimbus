// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { ArtGame } from "./ArtGame";
import type { ArtView } from "./ArtView";
import type { AutoView } from "./AutoView";
import type { ConflictInfo } from "./ConflictInfo";
import type { GameSource } from "./GameSource";
import type { Health } from "./Health";
import type { LastPlayed } from "./LastPlayed";
import type { PlaytimeSummary } from "./PlaytimeSummary";
import type { ReplacedView } from "./ReplacedView";
import type { SaveFormat } from "./SaveFormat";
import type { StatusReport } from "./StatusReport";
import type { SteamView } from "./SteamView";
import type { StoreView } from "./StoreView";
import type { Unplaced } from "./Unplaced";

export type GameView = { key: string, name: string, 
/**
 * The name it is matched by when the user renamed it (`GameEntry::title`).
 */
title: string | null, adapter: string | null, adapterName: string | null, platform: string | null, exe: string | null, exeExists: boolean, 
/**
 * The game itself is on this PC; otherwise the library shows it grey,
 * as saves only (see `games::playable`).
 */
playable: boolean, install: string | null, args: string, saves: Array<string>, 
/**
 * The save locations as the game keeps them (`{ludusavi}` when it
 * keeps Ludusavi's beside the user's own): what its settings edit.
 */
ownSaves: Array<string>, 
/**
 * Ludusavi's database says where its saves are, alone or beside the
 * user's own locations (`spec::SaveSpec::ludusavi_title`).
 */
byLudusavi: boolean, exclude: Array<string>, waitFor: Array<string>, customSaves: boolean, 
/**
 * What an empty list of save locations means: the rule's, or for a
 * game in Ludusavi's database the locations it gives on this PC.
 */
defaultSaves: Array<string>, defaultWaitFor: Array<string>, 
/**
 * Effective: upload when the game process exits, not when the launcher closes.
 */
uploadOnGameExit: boolean, hasGameProcess: boolean, ludusaviTitle: string | null, autoSync: boolean, steam: SteamView | null, health: Health, art: ArtView, running: boolean, lastSyncAt: string | null, lastSyncedDevice: string | null, conflict: ConflictInfo | null, lastError: string | null, pending: number, 
/**
 * The last check of the game, as `check_game` returned it (kept as JSON
 * in the game's state, `sync::note_check`).
 */
lastCheck: StatusReport | null, 
/**
 * The game's playtime over all its versions and devices (from local
 * data; refreshed by every sync): the same for each of its versions.
 */
playtime: PlaytimeSummary, 
/**
 * Emulator / recomp / PC game…, for the library's badges and groups.
 */
source: GameSource, 
/**
 * Which game this is a version of: the key of the first of its
 * versions in the save library (see `savelib::families`).
 */
family: string, 
/**
 * The user's "same game" link (`solo:…` = kept apart).
 */
link: string | null, 
/**
 * It shares the save line of another version through matched folders
 * (`join`), which the user can take back.
 */
joined: boolean, 
/**
 * It reads and writes that line through the Xbox app's save containers
 * (`bind::Codec::Wgs`): writing into them is experimental, and the app
 * says so before it does.
 */
xboxContainers: boolean, 
/**
 * The last time saves of the cloud replaced the ones here, while that
 * can still be undone (`sync::undo`).
 */
replaced: ReplacedView | null, 
/**
 * Saves of a version from the cloud that have no folder on this device
 * yet: the game page asks where they go (`placement`).
 */
unplaced?: Unplaced, 
/**
 * For a game Steam installed: who keeps its saves.
 */
store: StoreView | null, 
/**
 * The game platform that installed it on this device (`steam`, `xbox`,
 * `epic`…), when it is known: the Games page's categories.
 */
installedBy: string | null, 
/**
 * What its saves are: which versions can take them (「存档转换」).
 */
format: SaveFormat, 
/**
 * The collection's shelves its card is on (`finished`, `archived`).
 */
shelves?: Array<string>, 
/**
 * Newer saves of its own line come here by themselves (through Steam,
 * or Steam Cloud): a newer version in the cloud needs nothing from the
 * user ([`auto_pull`]).
 */
autoPull: boolean, 
/**
 * Online auto-sync of its save line ([`sync::auto`]): on as its card
 * said last, and why it can't be turned on here, if it can't.
 */
auto: AutoView, 
/**
 * When this version was last played, from the best signal there is
 * ([`lastplayed`]).
 */
lastPlayed: LastPlayed | null, 
/**
 * The version of its game being played now ([`lastplayed::current`]):
 * the library's card shows it, the game's page opens on it.
 */
current: boolean, 
/**
 * The game on SteamGridDB the user took artwork from: what the artwork
 * picker searches for.
 */
artGame?: ArtGame, };
