// What the panel says of a game, by what the app answers
// (docs/steam-plugin.md). Who syncs a game Steam installed is the app's to say
// (`store`, `syncNote`): nothing here concludes it from how the game is set.
// Without Steam or React, so that app/test_steam_cloud_back.mjs can go through
// every way such a game can stand.
import type { Text } from "./index";

export type Phase = "idle" | "syncing" | "preLaunch" | "playing" | "uploading";

export interface Backlog {
  state: "uploading" | "waiting";
  versions: number;
  bytes: number;
}

/** API 7: the saves here as the last check found them. */
export interface LocalSaves {
  hash: string;
  files: number;
  size: number;
  at: string | null;
}

/** What a game's status and the list both have of it. */
export interface State {
  phase: Phase;
  status: string | null;
  conflict: boolean;
  lastError: string | null;
  autoSync?: boolean;
  /** API 4: who keeps the saves of a game Steam itself installed: "steam", "backup" or "managed". */
  store?: string | null;
  /** API 4: what is left to do in the background after playing. */
  backlog?: Backlog | null;
  local?: LocalSaves | null;
  /** API 13: one sentence on a game Steam installed that nobody syncs, or of which that can't be told; `null` when somebody does. */
  syncNote?: string | null;
}

export const mb = (n: number) => (n > 0 ? `${(n / 1024 / 1024).toFixed(1)} MB` : "");

/**
 * Nothing is synced or chosen from here for a game Steam installed that
 * Ludonimbus does nothing with (#327): Steam Cloud syncs it ("steam"), or
 * nobody does, as the app's note says ("note"). `null` for any other game.
 *
 * One that Ludonimbus took over and doesn't sync now is chosen again in
 * Ludonimbus. An app before API 13 says nothing of it, and still syncs it when
 * it is told to. While something works on it, that may be changing.
 */
export function leftTo(s: State): "steam" | "note" | null {
  const stopped = s.store === "managed" && !s.autoSync && s.syncNote !== undefined && (s.phase === "idle" || s.phase === "playing");
  if (s.store !== "steam" && !stopped) return null;
  return s.syncNote ? "note" : "steam";
}

/** All there is to say on the page of such a game ({@link leftTo}). */
export const leftText = (t: Text, s: State) => (leftTo(s) ? s.syncNote || t.steamKeeps : null);

/**
 * Why the last sync failed. Without an error the app gives its note on who
 * syncs the game in `lastError` too, for panels that don't know `syncNote`:
 * that is shown as what it is.
 */
export const errorOf = (s: State) => (s.lastError === s.syncNote ? null : s.lastError);

/** The newer saves in the cloud are taken back (a sync the user starts takes them). */
export const takesBack = (status: string | null) => status === "savesMissing" || status === "cloudNewer" || status === "canRestore";

export const inConflict = (s: State) => s.conflict || s.status === "conflict";

/** How the game's saves stand. Nothing where the app's note says who syncs it, and nobody here does. */
export function stateText(t: Text, s: State): string {
  // What is due after playing is said once it was played.
  const b = s.phase === "playing" ? null : s.backlog;
  // Played, and the cloud doesn't have it yet: said first.
  if (b) return b.state === "uploading" ? t.backlogUploading(mb(b.bytes)) : s.status === "offline" ? t.backlogWaiting : t.backlogQueued(mb(b.bytes));
  const left = leftTo(s);
  if (left) return left === "steam" ? t.steamCloud : "";
  if (s.store === "backup" && s.status === "synced") return t.backedUp;
  if (!s.status) return t.notChecked;
  // The folder of some saves is gone, the others are here.
  if (s.status === "savesMissing" && s.local?.files) return t.someMissing;
  return t.status[s.status] ?? "";
}

/** What the list says under the game's name. */
export const rowText = (t: Text, s: State) => [stateText(t, s), inConflict(s) ? null : errorOf(s), s.syncNote].filter(Boolean).join(" · ");
