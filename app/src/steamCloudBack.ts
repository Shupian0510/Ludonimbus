// 「不再管理」 of a game Steam installed whose Steam Cloud is off for
// Ludonimbus's sake (#344): the Steam plugin turns it on again as the game
// leaves the library, and without one the user turns it on in Steam. When
// whose sake it is off for can't be told just now (Steam's settings can't
// be read), nothing is turned unless that can be told as the game leaves:
// the user may have turned it off, and is asked to look. The confirmation
// can't say that it stays off: Steam's settings may be read by then.
// Said before, in the confirmation, and after, by what Steam did. The
// desktop's and the handheld's 「不再管理」 both use this. So do the Steam
// control's choices on the game page and in the list of Steam's games:
// stopping 「同步」 of a game whose Steam Cloud is off for Ludonimbus's sake
// gives it back to Steam Cloud first (#327), as the backend says.
import { api, type GameView, type SteamCloudBack } from "./api";
import { msg } from "./i18n";

/**
 * Whether the Steam control offers Steam Cloud's choices for a game
 * (不备份 | 备份 | 同步, not 不管 | 同步): Steam Cloud keeps it, as Steam
 * says (`cloudUsed`), or Ludonimbus lets go of it only by giving it back to
 * Steam Cloud (`givesCloudBack`: the backend's rule, the one it refuses to
 * stop syncing by). Steam's files needn't show Steam Cloud's use of such a
 * game (Steam may not have synced it here yet), and 不管 would be refused.
 */
export function offersSteamCloud(a: { cloudUsed: boolean; givesCloudBack: boolean }): boolean {
  return a.cloudUsed || a.givesCloudBack;
}

/**
 * Whether choosing 不备份 gives the game back to Steam Cloud first: the
 * backend says Ludonimbus lets go of it only so, or it leaves 同步 (or a
 * stopped one, `unsynced`) for Steam Cloud, which keeps it. Not given back
 * (the user said no, or Steam didn't take it): nothing changes, and
 * Ludonimbus still syncs it.
 */
export function givesBackFirst(g: { use: string; cloudUsed: boolean; givesCloudBack: boolean }): boolean {
  return g.givesCloudBack || ((g.use === "sync" || g.use === "unsynced") && g.cloudUsed);
}

/** What the confirmation says about Steam Cloud too ("" for nothing): a read that fails says nothing. */
export async function removalCloudNote(game: GameView): Promise<string> {
  if (!game.store) return "";
  const s = await api.steamCloudStatus(game.key).catch(() => null);
  if (!s?.cloudOffForLudonimbus) return "";
  const c = msg().game.config;
  if (s.cloudBackUnsure) return s.plugin?.cloud ? c.removeCloudUnsureOn : c.removeCloudUnsureOff;
  return s.plugin?.cloud ? c.removeCloudOn : c.removeCloudOff;
}

/** The toast once the game is out of the library: its words and tone. */
export function removedToast(back: SteamCloudBack): { text: string; tone: "ok" | "warn" } {
  const c = msg().game.config;
  if (back === "on") return { text: c.removedCloudOn, tone: "ok" };
  if (back === "off") return { text: c.removedCloudOff, tone: "warn" };
  if (back === "unsure") return { text: c.removedCloudUnsure, tone: "warn" };
  return { text: c.removed, tone: "ok" };
}
