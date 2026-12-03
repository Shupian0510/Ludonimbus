// How a game syncs by itself on this device, said as what happens rather
// than as a switch's name (docs/archive/plan-positioning.md §2): who uploads when,
// and whether newer saves in the cloud come here by themselves.
import type { GameView, Overview, StatusReport } from "./api";
import { msg } from "./i18n";

/**
 * - `paused`: syncing is paused on this device; nothing goes up or comes down.
 * - `off`: the game's auto-sync is off; it syncs when the user says so.
 * - `steamLaunch`: started from Steam through the launch wrapper: the cloud's
 *   newer saves of its own version come first, saves go up when it exits
 *   (`sync::pulls_by_itself`); started any other way, the tray uploads.
 * - `background`: a Steam game Ludonimbus manages without the wrapper: the
 *   tray takes newer saves while it isn't running and uploads after it.
 * - `steamCloud`: Steam Cloud keeps the saves; Ludonimbus stores versions of
 *   them and never writes into them.
 * - `onExit`: the tray uploads after the game exits; newer saves in the
 *   cloud wait for the user ("取回").
 * - `online`: online auto-sync is on for its line (`sync/auto.rs`): the
 *   tray uploads after the game exits and takes the other devices' newer
 *   saves in the background, once the game has been closed a while.
 * - `byHand`: the tray can't tell when the game runs (no program, no
 *   process known): it uploads when the user syncs.
 * - `none`: a game Steam installed, set to 「不备份」: Steam Cloud keeps its
 *   saves and Ludonimbus does nothing with it; what it backed up before
 *   stays in the cloud.
 */
export type SyncRule = "paused" | "off" | "steamLaunch" | "background" | "steamCloud" | "onExit" | "online" | "byHand" | "none";

/** Saves the cloud's newer saves can simply replace: none here, or an older version of the line (as an import takes them, core cloudimport.rs). */
export const takeable = (c?: StatusReport) => !!c && (c.status === "canRestore" || c.status === "cloudNewer" || c.status === "savesMissing") && !c.tooNew;

/** Xbox app games start through this, which every one of them shares: the tray doesn't go by it. */
const XBOX_HELPER = /gamelaunchhelper\.exe$/i;

/**
 * A game Steam installed that the user set to 「不备份」 (docs/ui-design.md
 * §4, "存档库"): its entry and its history in the cloud stay, but Ludonimbus
 * keeps nothing of it now. The same choice as `useOf` gives "none" for an
 * entry in the library.
 */
export function notBackedUp(game: GameView): boolean {
  return !!game.store && !game.autoSync;
}

export function syncRuleOf(game: GameView, paused: Overview["paused"]): SyncRule {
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
