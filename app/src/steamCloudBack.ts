// 「不再管理」 of a game Steam installed whose Steam Cloud is off for
// Ludonimbus's sake (#344): the Steam plugin turns it on again as the game
// leaves the library, and without one the user turns it on in Steam. When
// whose sake it is off for can't be told just now (Steam's settings can't
// be read), nothing is turned unless that can be told as the game leaves:
// the user may have turned it off, and is asked to look. The confirmation
// can't say that it stays off: Steam's settings may be read by then.
// Said before, in the confirmation, and after, by what Steam did. The
// desktop's and the handheld's 「不再管理」 both use this.
import { api, type GameView, type SteamCloudBack } from "./api";
import { msg } from "./i18n";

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
