// The Decky plugin's install, the same in Settings, the big screen, both
// first-run guides and after an update (updates.ts): whether Ludonimbus can
// put it in from here, and what to say once it did.
import { api, type DeckyInfo, type DeckyInstalled } from "../api";
import { msg } from "../i18n";
import type { useUi } from "./ui";

/** A terminal, DroidDeck's Decky, or Decky Loader itself (no terminal or password) can take it. */
export const deckyCanInstall = (d: DeckyInfo) => d.terminal || d.direct || d.api;

/** Sent to the window once the plugin was put in: whoever says that a newer one waits (updates.ts) looks again. */
export const DECKY_PUT_IN = "ludonimbus-decky-put-in";

/** Install the plugin, or update the one in Decky, and tell. */
export async function deckyPutIn(d: DeckyInfo, ui: ReturnType<typeof useUi>) {
  deckyDone(await api.deckyInstall(), ui, d.installed != null ? d.bundled : undefined);
  window.dispatchEvent(new Event(DECKY_PUT_IN));
}

/** What to tell after `api.deckyInstall()`; `to`: it was an update, to that version. */
export function deckyDone(r: DeckyInstalled, ui: ReturnType<typeof useUi>, to?: string) {
  const h = msg().handheld;
  if (r.how === "direct") ui.note(to ? h.deckyDroidUpdated(to) : h.deckyDroidDone);
  else if (r.how === "loader" && to) ui.toast(h.deckyUpdated(to));
  else if (r.how === "loader") ui.note(h.deckyLoaderDone);
  else ui.note(h.deckyTerminal, "info");
  // The background service went on just now and stops when switching to Game Mode.
  if (r.lingering === false) ui.note(h.serviceLinger, "info");
}
