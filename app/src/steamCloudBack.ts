// What the window does with a game Steam installed, worked out from what the
// backend says of it (`SteamCloudStatus`), apart from the components that
// show it: the Steam control on the game's page and in the lists of Steam's
// games (SteamGames.tsx), the take-over dialog (SteamCloud.tsx), and
// 「不再管理」 on the desktop and the handheld.
//
// Which choices there are, which one is lit and how Steam Cloud is marked is
// the backend's word, one rule for the page and the lists (`shown`, core
// steamcloud.rs). Here: what a choice does. Every combination is in
// crates/core/tests/fixtures/steam_choices.json, which this file's test and
// the backend's both go through (docs/testing.md).
import { api, type GameView, type SteamCloudBack, type SteamCloudMark, type SteamCloudStatus, type SteamCloudUse } from "./api";
import { msg } from "./i18n";

/** What the user can choose for a game Steam installed. */
export type SteamUse = Exclude<SteamCloudUse, "unsynced">;

/** What a choice does to a game in the library (`steamPlan`). */
export interface SteamPlan {
  /**
   * Done first; while it isn't (the user said no, or it failed), the game
   * stays as it was. `giveBack`: back to Steam Cloud. `takeOver`: the
   * take-over dialog, which does the rest itself.
   */
  first: "giveBack" | "takeOver" | null;
  /** Then: whether its entry backs up or syncs by itself. */
  autoSync: boolean;
}

/**
 * What choosing `to` does to a game in the library that stands as `s` says
 * (read as it is chosen: what a list showed may be from before).
 *
 * - 同步 of a game that is Steam Cloud's in Ludonimbus (backup only, whatever
 *   its switches say now) takes it over: only turning its auto-sync on would
 *   leave it backup only, with nobody syncing it. So does one Ludonimbus
 *   doesn't sync whose Steam Cloud is on. Any other is Ludonimbus's already.
 * - 备份 and 不备份 of a game Ludonimbus keeps give it back to Steam Cloud
 *   first, so that nobody syncing it isn't what is left (#327); 不备份 also
 *   whenever the backend says it is let go of only so. A game without Steam
 *   Cloud's choices is left as it is (不管).
 */
export function steamPlan(s: Pick<SteamCloudStatus, "mode" | "shown" | "givesCloudBack">, to: SteamUse): SteamPlan {
  const ours = s.mode === "managed" || s.mode === "unsynced";
  if (to === "sync") return { first: !ours || s.shown.cloud === "on" ? "takeOver" : null, autoSync: true };
  if (to === "backup") return { first: ours ? "giveBack" : null, autoSync: true };
  return { first: s.givesCloudBack || (ours && s.shown.cloudChoices) ? "giveBack" : null, autoSync: false };
}

/**
 * What is said once a game was given back to Steam Cloud and set to `to`, by
 * how Steam Cloud stands with it then. `turnOn`: it is still off, the user's
 * to turn on in Steam.
 */
export function givenBack(to: Exclude<SteamUse, "sync">, cloud: SteamCloudMark, name: string): { text: string; turnOn: boolean } {
  const c = msg().steamCloud;
  const u = msg().steamUse;
  const backup = to === "backup";
  if (cloud === "on") return { text: backup ? c.handedBackOn : c.handedBackNoneOn, turnOn: false };
  if (cloud === "off") return { text: backup ? c.handedBack : c.handedBackNone, turnOn: true };
  return { text: backup ? u.backupOn(name) : u.noneOn(name), turnOn: false };
}

/**
 * What the game's page says under the control when the game isn't synced as
 * its choice says (`null`: it is, or it was left alone, 不管).
 *
 * - `unsynced`: taken over, and Ludonimbus doesn't sync it now; Steam Cloud
 *   is off.
 * - `halfway`: a hand-over that went no further: Steam Cloud is off for
 *   Ludonimbus's sake, the game still backup only (#344). It can go on, or
 *   Steam Cloud on again.
 * - `off`, `offLeft`: backed up, or not even that (不备份), with Steam Cloud
 *   off otherwise: turned off by the user, or given back without a Steam
 *   plugin and not turned on in Steam yet. Theirs to change.
 * - `noCloud`, `noCloudLeft`: the same with a game Steam says has no Steam
 *   Cloud (it was added while Steam's settings couldn't be read).
 * - `onAgain`: still 「同步」, but the user turned Steam Cloud on again: the
 *   next look at it, before anything syncs, makes the game 「备份」.
 * - `unsure`, `halfwayUnsure`: Steam Cloud reads on, and is marked as off all
 *   the same: only Steam's files say so, and they can't tell (from before it
 *   was turned off, or not readable just now). A sync only uploads then.
 */
export type SteamNotice = "unsynced" | "halfway" | "halfwayUnsure" | "off" | "offLeft" | "noCloud" | "noCloudLeft" | "onAgain" | "unsure";

export function steamNotice(s: Pick<SteamCloudStatus, "shown" | "cloudUsed" | "cloudEnabled" | "globalEnabled" | "cloudOffForLudonimbus">): SteamNotice | null {
  const { now, cloudChoices, cloud } = s.shown;
  const unsure = cloud === "off" && s.cloudUsed && s.cloudEnabled && s.globalEnabled;
  if (now === "unsynced") return "unsynced";
  if (now === "sync") return unsure ? "unsure" : cloud === "on" ? "onAgain" : null;
  if (!cloudChoices || cloud === "on") return null;
  const backedUp = now === "backup";
  if (backedUp && s.cloudOffForLudonimbus) return unsure ? "halfwayUnsure" : "halfway";
  if (cloud === "off") return backedUp ? "off" : "offLeft";
  return backedUp ? "noCloud" : "noCloudLeft";
}

/** What the take-over dialog shows before it takes a game over (`takeOverSteps`). */
export interface TakeOverSteps {
  /** The Steam plugin turns Steam Cloud off: this dialog is the one confirmation. */
  ask: boolean;
  /** Steam finished syncing it with Steam Cloud. `null`: not waited for (Steam Cloud doesn't keep it). */
  synced: boolean | null;
  /** Steam Cloud is off for it, by its own switch or the account's. `null`: it has none. */
  off: boolean | null;
}

/** The same the backend asks for (`take_over`, `take_over_through`); before it was read (`null`), nothing is done yet. */
export function takeOverSteps(s: Pick<SteamCloudStatus, "shown" | "synchronized" | "cloudUsed" | "cloudEnabled" | "globalEnabled" | "plugin"> | null): TakeOverSteps {
  if (!s) return { ask: false, synced: false, off: false };
  const hasCloud = s.shown.cloud !== "none";
  const off = !s.cloudEnabled || !s.globalEnabled;
  return { ask: !!s.plugin?.cloud && hasCloud && !off, synced: s.cloudUsed ? s.synchronized : null, off: hasCloud ? off : null };
}

/** Which of the confirmation's sentences on Steam Cloud 「不再管理」 says of the game (`null`: none). */
export type RemovalNote = "removeCloudOn" | "removeCloudOff" | "removeCloudUnsureOn" | "removeCloudUnsureOff" | "removeCloudStaysOff";

/**
 * A game whose Steam Cloud is off for Ludonimbus's sake (#344): the Steam
 * plugin turns it on again as the game leaves the library, and without one
 * the user turns it on in Steam. When whose sake it is off for can't be told
 * just now (Steam's settings can't be read), nothing is turned unless that
 * can be told as the game leaves: the user may have turned it off, and is
 * asked to look. The confirmation can't say that it stays off then: Steam's
 * settings may be read by then. Off otherwise, it stays as it is, and
 * nothing syncs the game once Ludonimbus let go of it.
 */
export function removalNote(s: Pick<SteamCloudStatus, "shown" | "cloudOffForLudonimbus" | "cloudBackUnsure" | "plugin">): RemovalNote | null {
  if (!s.cloudOffForLudonimbus) return s.shown.cloud === "off" ? "removeCloudStaysOff" : null;
  if (s.cloudBackUnsure) return s.plugin?.cloud ? "removeCloudUnsureOn" : "removeCloudUnsureOff";
  return s.plugin?.cloud ? "removeCloudOn" : "removeCloudOff";
}

/** What the confirmation says about Steam Cloud too ("" for nothing): a read that fails says nothing. */
export async function removalCloudNote(game: GameView): Promise<string> {
  if (!game.store) return "";
  const s = await api.steamCloudStatus(game.key).catch(() => null);
  const note = s && removalNote(s);
  return note ? msg().game.config[note] : "";
}

/** The toast once the game is out of the library: its words and tone. */
export function removedToast(back: SteamCloudBack): { text: string; tone: "ok" | "warn" } {
  const c = msg().game.config;
  if (back === "on") return { text: c.removedCloudOn, tone: "ok" };
  if (back === "off") return { text: c.removedCloudOff, tone: "warn" };
  if (back === "unsure") return { text: c.removedCloudUnsure, tone: "warn" };
  return { text: c.removed, tone: "ok" };
}
