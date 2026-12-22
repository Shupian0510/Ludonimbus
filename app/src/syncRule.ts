// How a game syncs by itself on this device, said as what happens rather
// than as a switch's name (docs/archive/plan-positioning.md §2): who uploads when,
// and whether newer saves in the cloud come here by themselves.
import type { GameView, Overview, StatusReport, SteamCloudShown } from "./api";
import { msg } from "./i18n";

/**
 * - `paused`: syncing is paused on this device; nothing goes up or comes down.
 * - `off`: the game's auto-sync is off; it syncs when the user says so.
 * - `steamLaunch`: started from Steam through the launch wrapper: the cloud's
 *   newer saves of its own version come first, saves go up when it exits
 *   (`sync::pulls_by_itself`); started any other way, the tray uploads.
 * - `background`: a Steam game Ludonimbus manages without the wrapper: the
 *   tray takes newer saves while it isn't running and uploads after it.
 * - `steamCloud`: the saves are left to Steam Cloud; Ludonimbus stores
 *   versions of them and never writes into them.
 * - `onExit`: the tray uploads after the game exits; newer saves in the
 *   cloud wait for the user ("取回").
 * - `online`: online auto-sync is on for its line (`sync/auto.rs`): the
 *   tray uploads after the game exits and takes the other devices' newer
 *   saves in the background, once the game has been closed a while.
 * - `byHand`: the tray can't tell when the game runs (no program, no
 *   process known): it uploads when the user syncs.
 * - `none`: a game Steam installed, set to 「不备份」: its saves are left to
 *   Steam Cloud and Ludonimbus does nothing with it; what it backed up
 *   before stays in the cloud.
 * - `unsynced`: a game Steam installed that is Ludonimbus's to sync, and it
 *   doesn't: set to 「不管」 as it has no Steam Cloud, or left so by an older
 *   version (#327). Once Steam Cloud is found on it is one set to 「不备份」.
 *
 * This goes by the entry. How Steam Cloud stands with a game Steam installed
 * is read from Steam: where that makes it something else (nobody syncs the
 * game, or that can't be told), the head of the game's page says that instead
 * (`steamRule`, steamCloudBack.ts).
 */
export type SyncRule = "paused" | "off" | "steamLaunch" | "background" | "steamCloud" | "onExit" | "online" | "byHand" | "none" | "unsynced";

/** Saves the cloud's newer saves can simply replace: none here, or an older version of the line (as an import takes them, core cloudimport.rs). */
export const takeable = (c?: StatusReport) => !!c && (c.status === "canRestore" || c.status === "cloudNewer" || c.status === "savesMissing") && !c.tooNew;

/** Xbox app games start through this, which every one of them shares: the tray doesn't go by it. */
const XBOX_HELPER = /gamelaunchhelper\.exe$/i;

/**
 * A game Steam installed that the user set to 「不备份」 (docs/ui-design.md
 * §4, "存档库"): its entry and its history in the cloud stay, but Ludonimbus
 * keeps nothing of it now. The same choice as the Steam control's 「不备份」
 * (or 「不管」) for an entry in the library.
 */
export function notBackedUp(game: GameView): boolean {
  return !!game.store && !game.autoSync;
}

/** A game Steam installed whose saves Steam Cloud keeps too (backup only, or 「不备份」): it notices when they change. */
export function steamCloudKeeps(game: { store?: GameView["store"] }): boolean {
  return !!game.store && (game.store.mode === "backup" || game.store.mode === "steam");
}

/** `steam`: how a game Steam installed stands with Steam Cloud, where that was read. */
export function syncRuleOf(game: GameView, paused: Overview["paused"], steam: SteamCloudShown | null = null): SyncRule {
  // Steam Cloud syncs it when it is on, which its entry says only after the next look at it.
  if (game.store?.mode === "unsynced" && steam?.syncs !== "steamCloud") return "unsynced";
  if (notBackedUp(game)) return "none";
  if (paused) return "paused";
  if (!game.autoSync) return "off";
  if (game.store) {
    if (game.store.mode === "managed") return game.store.wrapper ? "steamLaunch" : "background";
    return "steamCloud";
  }
  // Online auto-sync: the other devices' progress comes by itself too.
  if (game.auto.on) return "online";
  // Through Steam only while the shortcut still starts the wrapper.
  if (game.steam?.enabled && game.health.state === "ok") return "steamLaunch";
  // The tray knows the game runs by its process names (`catchup::watch_names`).
  const watched = game.hasGameProcess || (!!game.exe && !XBOX_HELPER.test(game.exe));
  return watched ? "onExit" : "byHand";
}

/** The rule in a few words (`short`: for the library's list), and what it means in full. */
export function syncRuleText(rule: SyncRule): { text: string; short: string; hint: string } {
  const r = msg().syncRule;
  return { text: r.text[rule], short: r.short[rule], hint: r.hint[rule] };
}
