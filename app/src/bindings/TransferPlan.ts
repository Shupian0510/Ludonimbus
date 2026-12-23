// Generated from the Rust types by ts-rs. Don't edit: change the Rust type, then run `cargo test -p ludonimbus-app export_bindings` (docs/development.md).
import type { MigrationBlocker } from "./MigrationBlocker";
import type { MigrationConversion } from "./MigrationConversion";
import type { MigrationKeep } from "./MigrationKeep";
import type { MigrationLeft } from "./MigrationLeft";
import type { MigrationOpen } from "./MigrationOpen";
import type { MigrationSide } from "./MigrationSide";
import type { MigrationSlot } from "./MigrationSlot";
import type { TransferItem } from "./TransferItem";

export type TransferPlan = { source: MigrationSide, target: MigrationSide, 
/**
 * Same save layout: applied like a restore.
 */
same: boolean, fromXbox: boolean, toXbox: boolean, 
/**
 * The game's rule in `xbox-saves.yaml` (`None`: the generic rule).
 */
xboxRule: string | null, items: Array<TransferItem>, 
/**
 * Files whose slot the user picks.
 */
open: Array<MigrationOpen>, 
/**
 * Files that stay behind, and why.
 */
left: Array<MigrationLeft>, 
/**
 * The target's save slots a file can be sent to instead.
 */
slots: Array<MigrationSlot>, 
/**
 * Into an Xbox version: the files it has no save slot for that a new
 * slot can take, named the way the game's rule reads them back
 * ([`xboxsaves::new_slot`]). They stay behind unless the user asks
 * for new slots ([`Request::new_slots`]), experimental.
 */
newSlots: Array<string>, 
/**
 * What stops it now; empty when it can go ahead.
 */
blockers: Array<MigrationBlocker>, keep: MigrationKeep, 
/**
 * The target folder the files go into.
 */
base: string | null, 
/**
 * How many files land on a file the target already has.
 */
matched: number, 
/**
 * The target has no saves yet: play it once and save, or pick its save
 * folder.
 */
needsFolder: boolean, 
/**
 * The two versions have different save formats ([`savelib::save_scope`]):
 * the files are rarely usable as they are. Only versions the user linked
 * by hand get here.
 */
crossPlatform: boolean, 
/**
 * The rule both versions follow (`rules/games/`): the saves
 * go into the rule's folder file for file, whatever the platforms.
 */
formatRule: string | null, 
/**
 * The game version that wrote the source's saves, and the target's
 * current saves (where the rule says how to read it).
 */
sourceVersion: string | null, targetVersion: string | null, 
/**
 * The source's saves are from a newer game version than the target's,
 * and the game can't load saves of a newer version: the target may need
 * updating first.
 */
tooNew: boolean, 
/**
 * The target is a Switch version only in the cloud (the console itself):
 * the result is uploaded as its newest version, and the Switch gets it
 * at its next sync.
 */
cloudTarget: boolean, 
/**
 * The target is a game Steam installed whose saves Steam Cloud keeps
 * too, or may: Steam notices the new saves at its next sync and may ask
 * which to keep ([`crate::steamcloud::Shown::may_ask`]).
 */
steamCloud: boolean, 
/**
 * The rule's formats differ between the two platforms: the saves are
 * converted on the way ([`crate::convert`]).
 */
conversion: MigrationConversion | null, 
/**
 * Why they couldn't be ([`Blocker::Unconvertible`]).
 */
unconvertible: string | null, 
/**
 * Nothing says what the converted save is called in the target yet
 * ([`Blocker::NeedsSave`]).
 */
needsSave: boolean, };
