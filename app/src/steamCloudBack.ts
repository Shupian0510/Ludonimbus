// What the window does with a game Steam installed and what it says of it,
// by what the backend concluded (`SteamCloudStatus`, core steamcloud.rs),
// apart from the components that show it: the Steam control on the game's
// page and in the lists of Steam's games (SteamGames.tsx), the take-over
// dialog (SteamCloud.tsx), and 「不再管理」 on the desktop and the handheld.
//
// The backend says which choices there are and which one is lit, how Steam
// Cloud stands with the game and who syncs it (`shown`), what a choice takes
// first (`first`) and what becomes of Steam Cloud when the game leaves the
// library (`leaving`). Nothing of that is worked out here again: this file
// has the words, one for every answer (one without words doesn't compile).
// After something was done the state is read again, and what is said goes by
// that. Every state is in crates/core/tests/fixtures/steam_choices.json,
// which this file's test and the backend's both go through (docs/testing.md).
import { api, type GameView, type SteamCloudBack, type SteamCloudLeaving, type SteamCloudShown, type SteamCloudStatus, type SteamCloudUnsure, type SteamCloudUse, type SteamGameSyncs, type SteamUseFirst } from "./api";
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
  first: SteamUseFirst | null;
  /** Then: whether its entry backs up or syncs by itself. */
  autoSync: boolean;
}

/** What choosing `to` does to a game in the library that stands as `s` says (read as it is chosen: what a list showed may be from before). */
export function steamPlan(s: Pick<SteamCloudStatus, "first">, to: SteamUse): SteamPlan {
  return { first: s.first[to], autoSync: to !== "none" };
}

/** The choices the control has for a game: 不备份 | 备份 | 同步, or without Steam Cloud's choices 不管 | 同步. */
export function steamUseChoices({ cloudChoices }: Pick<SteamCloudShown, "cloudChoices">): Array<{ to: SteamUse; name: string; title: string }> {
  const u = msg().steamUse;
  return cloudChoices
    ? [
        { to: "none", name: u.none, title: u.noneTitle },
        { to: "backup", name: u.backup, title: u.backupTitle },
        { to: "sync", name: u.sync, title: u.syncTitle },
      ]
    : [
        { to: "none", name: u.leave, title: u.noneTitle },
        { to: "sync", name: u.sync, title: u.syncNoCloudTitle },
      ];
}

/** The name of the choice a game is set to, as its control has it; 「没有在同步」 when none is lit. */
export function steamUseName(shown: Pick<SteamCloudShown, "now" | "cloudChoices">): string {
  return steamUseChoices(shown).find((c) => c.to === shown.now)?.name ?? msg().steamUse.unsynced;
}

/** What is said of a game that isn't synced as its choice says, or of which that can't be told. */
export interface SteamNotice {
  tone: "warn" | "info";
  text: string;
  /** How that came about, and what can be done about it. */
  hint: string;
  /**
   * What helps besides the control: having the Steam plugin turn Steam Cloud
   * on again, or the game's properties in Steam, where its switch is.
   */
  action: "reopen" | "properties" | null;
}

/** Why it can't be told how Steam Cloud stands, in words: within a sentence, and what makes it known. */
function unsureWords(unsure: SteamCloudUnsure | null): { why: string; how: string } {
  const u = msg().steamUse;
  const why = unsure ?? "cantRead";
  return { why: u.unsureWhy[why], how: u.unsureHow[why] };
}

/**
 * The game's page says this under the control, a list when Steam Cloud's mark
 * is pointed at, and a toast after a choice (`null`: the game is synced as its
 * choice says). `viaPlugin`: a Steam plugin that can turn Steam Cloud on is
 * connected.
 */
export function steamNotice(shown: SteamCloudShown, viaPlugin = false): SteamNotice | null {
  const { notice: n, sentences } = msg().steamUse;
  const { now, cloud, allOff, unsure } = shown;
  const { why, how } = unsureWords(unsure);
  // Steam isn't there to look in.
  const properties = unsure === "noSteam" ? null : "properties";
  /** Why Steam Cloud doesn't sync it. */
  const off = cloud === "none" ? n.why.none : allOff ? n.why.allOff : n.why.off;
  const nobody = n.nobody(off, n.we[now]);
  const turnItOn = allOff ? n.turnAllOn : n.turnOn;
  const said: Record<SteamGameSyncs, SteamNotice | null> = {
    ludonimbus: null,
    steamCloud: null,
    uploadsOnly: { tone: "warn", text: n.uploadsOnly(why), hint: sentences(n.uploadsOnlyHint, how), action: properties },
    steamCloudAgain: { tone: "info", text: n.again, hint: n.againHint, action: "properties" },
    unsure: {
      tone: now === "unsynced" ? "warn" : "info",
      text: n.unsure(why),
      hint: now === "unsynced" ? sentences(n.stoppedHint, how) : sentences(how, n.unsureHint),
      action: properties,
    },
    halfway: {
      tone: "warn",
      text: unsure ? n.halfwayUnsure(why) : n.halfway(off),
      hint: sentences(viaPlugin ? n.halfwayHint : n.halfwayHintNoPlugin, ...(unsure ? [how] : allOff ? [n.allOffToo] : [])),
      action: viaPlugin ? "reopen" : properties,
    },
    stopped: { tone: "warn", text: nobody, hint: cloud === "none" ? n.noCloudHint : sentences(n.stoppedHint, ...(allOff ? [n.allOffToo] : [])), action: null },
    off: { tone: "info", text: nobody, hint: n.offHint(turnItOn), action: allOff ? null : "properties" },
    noCloud: { tone: "info", text: nobody, hint: n.noCloudHint, action: null },
  };
  return said[shown.syncs];
}

/**
 * How the game syncs, where that isn't what its choice alone would say: a
 * part of `syncRuleOf` (syncRule.ts), which is what the window asks. `null`:
 * it is. `short`: for the library's list. `nobody`: no one syncs it, as far as
 * can be told.
 */
export function steamRule(shown: SteamCloudShown): { text: string; short: string; hint: string; nobody: boolean } | null {
  const notice = steamNotice(shown);
  if (!notice) return null;
  const { rule: r, sentences, stop } = msg().steamUse;
  const kept = shown.now === "backup" ? r.kept : r.notKept;
  const hint = sentences(stop(notice.text), notice.hint);
  switch (shown.syncs) {
    case "uploadsOnly":
      return { text: r.uploadsOnly, short: r.short.uploadsOnly, hint, nobody: false };
    case "steamCloudAgain":
      return { text: r.again, short: r.short.again, hint, nobody: false };
    default:
      return { text: (shown.unsure ? r.unsure : r.nobody) + kept, short: shown.unsure ? r.short.unsure : r.short.nobody, hint, nobody: true };
  }
}

/** A sentence for a toast. `properties`: the game's properties in Steam lead on from it. */
export interface Said {
  text: string;
  tone: "ok" | "warn";
  properties: boolean;
}

/**
 * What is said once the user's choice `to` was carried out: what was done, and
 * who syncs the game now, by its state as read after that (`shown`; `null`: it
 * couldn't be read). `gaveBack`: it was given back to Steam Cloud for it, whose
 * switch is the user's to turn on when it isn't on.
 */
export function steamChosen(to: SteamUse, shown: SteamCloudShown | null, name: string, gaveBack: boolean): Said {
  const u = msg().steamUse;
  const { then } = u;
  const did = to === "sync" ? u.syncOn(name) : gaveBack ? u.gaveBack[to] : to === "backup" ? u.backupOn(name) : shown?.cloudChoices === false ? u.leaveOn(name) : u.noneOn(name);
  if (!shown) return { text: did, tone: "ok", properties: false };
  const notice = steamNotice(shown);
  if (!notice) return { text: gaveBack ? u.sentences(u.stop(did), then.steamCloud) : did, tone: "ok", properties: false };
  const properties = notice.action === "properties";
  let now = notice.text;
  if (gaveBack && shown.cloud === "off") now = shown.allOff ? then.turnAllOn : then.turnOn;
  // Without Steam there is nowhere to look: the notice says why it can't be told.
  else if (gaveBack && shown.cloud === "unsure" && shown.unsure !== "noSteam") now = then.look(unsureWords(shown.unsure).why);
  return { text: u.sentences(u.stop(did), now), tone: "warn", properties };
}

/** What the take-over dialog shows before it takes a game over (`takeOverSteps`). */
export interface TakeOverSteps {
  /** The Steam plugin turns Steam Cloud off: this dialog is the one confirmation. */
  ask: boolean;
  /** Steam finished syncing it with Steam Cloud. `null`: not waited for (Steam Cloud doesn't keep it). */
  synced: boolean | null;
  /** Steam Cloud is off for it, by its own switch or the account's. `null`: it has none. */
  off: boolean | null;
  /** That can't be told (`off` isn't `true` then): why, and what makes it known. */
  unsure: { why: string; how: string } | null;
}

/** The same the backend asks for (`take_over`, `take_over_through`); before it was read (`null`), nothing is done yet. */
export function takeOverSteps(s: Pick<SteamCloudStatus, "shown" | "synced" | "plugin"> | null): TakeOverSteps {
  if (!s) return { ask: false, synced: false, off: false, unsure: null };
  const { cloud, unsure } = s.shown;
  return {
    ask: !!s.plugin?.cloud && (cloud === "on" || cloud === "unsure"),
    synced: s.synced,
    off: cloud === "none" ? null : cloud === "off",
    unsure: cloud === "unsure" ? unsureWords(unsure) : null,
  };
}

/** What the confirmation of 「不再管理」 says about Steam Cloud ("" for nothing; #344). */
export function removalNote(s: Pick<SteamCloudStatus, "shown" | "leaving">): string {
  const c = msg().game.config.removeCloud;
  const { why } = unsureWords(s.shown.unsure);
  const said: Record<SteamCloudLeaving, string> = {
    asItIs: "",
    turnsOn: c.turnsOn,
    turnOn: c.turnOn,
    looksAgain: c.looksAgain(why),
    maybeOurs: c.maybeOurs(why),
    staysOff: c.staysOff,
    allOff: c.allOff,
    look: c.look(why),
  };
  return said[s.leaving];
}

/** `removalNote` of a game as it stands now: a read that fails says nothing. */
export async function removalCloudNote(game: GameView): Promise<string> {
  if (!game.store) return "";
  const s = await api.steamCloudStatus(game.key).catch(() => null);
  return s ? removalNote(s) : "";
}

/** The toast once the game is out of the library: its words and tone. */
export function removedToast(back: SteamCloudBack): { text: string; tone: "ok" | "warn" } {
  const c = msg().game.config;
  const said: Record<SteamCloudBack, { text: string; tone: "ok" | "warn" }> = {
    asItWas: { text: c.removed, tone: "ok" },
    on: { text: c.removedCloud.on, tone: "ok" },
    off: { text: c.removedCloud.off, tone: "warn" },
    unsure: { text: c.removedCloud.unsure, tone: "warn" },
    allOff: { text: c.removedCloud.allOff, tone: "warn" },
  };
  return said[back];
}
