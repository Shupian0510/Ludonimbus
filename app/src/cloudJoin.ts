// 「从云端恢复」 into a version that is in the library already and keeps the very
// same files as the cloud's (a Switch game's recompilation, `keepsAlike`): the
// two sync from then on, as if turned on in the 「同步」 row of its page, and that
// brings the cloud's saves here. With other progress in it nothing is written:
// its page asks which to keep.
import { api, type CloudOnlyView, errorText } from "./api";
import { type Member, variantLabel } from "./components/SaveLibrary";
import { outcomeText } from "./format";
import { msg } from "./i18n";

/** What a version runs on, whether named as a device's platform (`console:switch`, `pc:epic`) or as its saves' kind (`switch`, `epic`). */
const kindOf = (platform: string) => platform.replace(/^(console|pc):/, "");

/** What came of it, in words. `done`: there is something to see on the version's page. */
export interface Joined {
  text: string;
  tone: "ok" | "info" | "warn" | "bad";
  done: boolean;
}

export async function joinVersion(game: CloudOnlyView, into: Member): Promise<Joined> {
  const s = msg().savelib;
  const label = variantLabel({ key: game.key, name: game.name, source: game.source, cloud: game, playable: false, family: game.family });
  const say = (text: string, tone: Joined["tone"] = "info", done = true): Joined => ({ text, tone, done });
  try {
    const { row } = await api.gameSync(into.key);
    const of = row.versions.filter((v) => kindOf(v.platform) === kindOf(game.format.kind ?? ""));
    if (of.length === 0) return say(s.noSavesOf(label), "info", false);
    // The saves of several users: theirs to choose.
    if (of.length > 1) return say(s.severalOf(label));
    const [v] = of;
    if (v.block && !v.on) return say(s.block[v.block].title(s.versionName(label, v.name ?? null)));
    const o = v.on ? await api.sync(into.key) : await api.turnSync(into.key, v.id, true);
    if (o.kind === "pulled") return say(s.added(into.name), "ok");
    return say(outcomeText(o, into.name), o.kind === "conflict" ? "warn" : o.kind === "upToDate" ? "ok" : "info");
  } catch (e) {
    return say(errorText(e), "bad", false);
  }
}
