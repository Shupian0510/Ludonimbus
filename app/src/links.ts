// Public links shown in the app.
import type { Lang } from "./i18n";

export const GITHUB_URL = "https://github.com/Shupian0510/Ludonimbus";

/** Community chat; the first-run guide and Settings show it once this is set. */
export const DISCORD_URL = "https://discord.gg/Y6vJfBtfeF";

const DOCS = "https://shupian0510.github.io/Ludonimbus/";

/** Where users withdraw a third-party app's authorization on Baidu's side (账号设置 → 授权管理). */
export const BAIDU_AUTHORIZATIONS_URL = "https://passport.baidu.com/v6/appAuthority";

/** PCGamingWiki's page of a game, at the section that says where its saves are. */
export function pcgwSaves(title: string): string {
  return `https://www.pcgamingwiki.com/wiki/${encodeURIComponent(title.trim().replace(/ /g, "_"))}#Save_game_data_location`;
}

/** A page of the documentation site in the interface language (Chinese at the root, English under /en/). */
export function docsUrl(lang: Lang, path = ""): string {
  return lang === "en" ? `${DOCS}en/${path}` : `${DOCS}${path}`;
}
