import { closingSteamIfAsked } from "../errors";
import { msg } from "../i18n";
import { useUi } from "./ui";

type Ui = ReturnType<typeof useUi>;

/**
 * Run a change that may need Steam closed. If the backend says Steam runs
 * (by its code, {@link closingSteamIfAsked}), ask once and let it close and
 * reopen Steam. Resolves to null when the user declines.
 */
export function withSteamClosed<T>(ui: Ui, f: (closeSteam: boolean) => Promise<T>): Promise<T | null> {
  const m = msg().steamAction;
  return closingSteamIfAsked(() => ui.confirm({ title: m.title, text: m.text, confirm: m.confirm }), f);
}
