// The Decky plugin's install, the same in Settings, the big screen and both
// first-run guides: whether Ludonimbus can put it in from here, and what to
// say once it did.
import type { DeckyInfo, DeckyInstalled } from "../api";
import { msg } from "../i18n";
import type { useUi } from "./ui";

/** A terminal, DroidDeck's Decky, or Decky Loader itself (no terminal or password) can take it. */
export const deckyCanInstall = (d: DeckyInfo) => d.terminal || d.direct || d.api;

/** What to tell after `api.deckyInstall()`. */
export function deckyDone(r: DeckyInstalled, ui: ReturnType<typeof useUi>) {
  const h = msg().handheld;
  if (r.how === "direct") ui.toast(h.deckyDroidDone, "ok");
  else if (r.how === "loader") ui.toast(h.deckyLoaderDone, "ok");
  else ui.toast(h.deckyTerminal);
  // The background service went on just now and stops when switching to Game Mode.
  if (r.lingering === false) ui.toast(h.serviceLinger);
}
