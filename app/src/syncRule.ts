// How a game syncs by itself on this device, said as what happens rather
// than as a switch's name (docs/archive/plan-positioning.md §2): who uploads when,
// and whether newer saves in the cloud come here by themselves.
//
// What happens isn't worked out here from how a game is set: the backend says
// how another device's newer saves get here (`GameView.comes`, core
// standing.rs) and who syncs a game Steam installed (`store.shown`, core
// steamcloud.rs). Whatever in the window says or counts either goes through
// this file (docs/ui-design.md §4).
import type { Comes, GameView, Overview, StatusReport } from "./api";
import { statusInfo } from "./format";
import { msg } from "./i18n";
import { steamRule } from "./steamCloudBack";

/**
 * - `paused`: syncing is paused on this device; nothing goes up or comes down.
 * - `off`: the game's auto-sync is off; it syncs when the user says so.
 * - `steamLaunch`: started from Steam through the launch wrapper: the cloud's
 *   newer saves of its own version come first, saves go up when it exits;
 *   started any other way, the tray uploads.
 * - `background`: a Steam game Ludonimbus syncs without the wrapper: the
 *   tray takes newer saves while it isn't running and uploads after it.
 * - `steamCloud`: Steam Cloud syncs it; Ludonimbus stores versions of its
 *   saves and never writes into them.
 * - `onExit`: the tray uploads after the game exits; newer saves in the
 *   cloud wait for the user ("取回").
 * - `online`: online auto-sync is on for its line (`sync/auto.rs`): the
 *   tray uploads after the game exits and takes the other devices' newer
 *   saves in the background, once the game has been closed a while.
 * - `byHand`: the tray can't tell when the game runs (no program, no
 *   process known): it uploads when the user syncs.
 * - `none`: a game Steam installed, set to 「不备份」: Steam Cloud syncs it and
 *   Ludonimbus does nothing with it; what it backed up before stays in the
 *   cloud.
 */
type Rule = "paused" | "off" | "steamLaunch" | "background" | "steamCloud" | "onExit" | "online" | "byHand" | "none";

/** How a game syncs, in words. */
export interface SyncRule {
  /** Its look (`rule-…`). `unsynced`: a game Steam installed that isn't synced as its choice says, or of which that can't be told (`steamRule`). */
  rule: Rule | "unsynced";
  text: string;
  /** In a few words, for the library's list. */
  short: string;
  /** What it means, in full. */
  hint: string;
  /** Nobody syncs the game, as far as can be told. */
  nobody: boolean;
}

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
export function notBackedUp(game: Pick<GameView, "store" | "autoSync">): boolean {
  return !!game.store && !game.autoSync;
}

/** Saves written into the game from elsewhere may have Steam ask which to keep: said beforehand (`t.steamCloud.restoreNote`). */
export function steamMayAsk(game: { store?: GameView["store"] }): boolean {
  return !!game.store?.shown.mayAsk;
}

/**
 * How the newer version a check found in the cloud gets here (core
 * standing.rs, `Comes::of`): as any does (`GameView.comes`), but one that the
 * game here may not load isn't taken by itself, and Steam Cloud knows nothing
 * of one that another version of the game made. `byHand`: it waits for the
 * user, and is counted and said so.
 */
export function comesOf(game: Pick<GameView, "comes">, check?: Pick<StatusReport, "head" | "tooNew">): Comes {
  const from = check?.head?.platform;
  const others = game.comes === "bySteam" && !!from && from !== STEAM_PLATFORM;
  return check?.tooNew || others ? "byHand" : game.comes;
}

/** Online auto-sync brings the other devices' progress here by itself (core `sync/auto.rs`): it can be on for a game that only uploads now. */
export function takesOnline(game: Pick<GameView, "auto" | "comes">): boolean {
  return game.auto.on && (game.comes === "atLaunch" || game.comes === "inBackground");
}

/** What the version of a game Steam installed is called in the cloud (core `sync::platform`). */
const STEAM_PLATFORM = "pc:steam";

/**
 * How a game's saves stand by its last check, in a word (`statusInfo`). Of one
 * set to 「不备份」 only that, whatever the check found: Ludonimbus keeps
 * nothing of it now. Of one it only backs up, not that they are synced.
 */
export function gameStatus(game: Pick<GameView, "store" | "autoSync">, check?: StatusReport | null): ReturnType<typeof statusInfo> {
  const t = msg();
  if (notBackedUp(game)) return { label: t.library.idle, tone: "muted", icon: "eye" };
  if (!check) return { label: t.library.notChecked, tone: "muted", icon: "clock" };
  const info = statusInfo(check.status, check.localFiles);
  return check.status === "synced" && game.store?.shown.now === "backup" ? { ...info, label: t.format.backedUp } : info;
}

export function syncRuleOf(game: GameView, paused: Overview["paused"]): SyncRule {
  const idle = notBackedUp(game);
  if (paused && !idle) return said("paused");
  // A game Steam installed isn't always synced as its choice says.
  const steam = game.store && steamRule(game.store.shown);
  if (steam) return { rule: "unsynced", ...steam };
  if (idle) return said("none");
  if (!game.autoSync) return said("off");
  switch (game.comes) {
    case "bySteam":
      return said("steamCloud");
    case "atLaunch":
      // With online auto-sync the other devices' progress comes without a launch too.
      return said(!game.store && game.auto.on ? "online" : "steamLaunch");
    case "inBackground":
      return said(game.store && !game.store.wrapper ? "background" : "online");
    case "paused":
      return said("paused");
    case "byHand": {
      // The tray knows the game runs by its process names (`catchup::watch_names`).
      const watched = game.hasGameProcess || (!!game.exe && !XBOX_HELPER.test(game.exe));
      if (!watched) return said("byHand");
      // What would have it synced before a launch, or that nothing does.
      const more = msg().syncRule.onExitMore;
      const then = game.xboxContainers ? more.xbox : game.store || game.steam ? more.inSteam : more.notInSteam;
      const rule = said("onExit");
      return { ...rule, hint: msg().steamUse.sentences(rule.hint, then) };
    }
  }
}

function said(rule: Rule): SyncRule {
  const r = msg().syncRule;
  return { rule, text: r.text[rule], short: r.short[rule], hint: r.hint[rule], nobody: false };
}
