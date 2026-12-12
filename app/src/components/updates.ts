// What is newer than what runs here: Ludonimbus (a release), and on Linux
// its Decky plugin. The app carries the plugin, so an update of the app
// brings a newer one along. Both views look by themselves (`useUpdates`):
// the desktop says it in the sidebar, the big screen asks once per version
// (handheld/Updates.tsx). The first start after an update puts the plugin in.
import { useCallback, useEffect, useRef, useState } from "react";
import { api, type DeckyInfo, errorText, type UpdateInfo } from "../api";
import { msg } from "../i18n";
import { DECKY_PUT_IN, deckyCanInstall, deckyDone } from "./decky";
import type { useUi } from "./ui";

export type Newer = {
  /** A newer Ludonimbus. */
  app: UpdateInfo | null;
  /** How the Decky plugin stands (Linux), older or not. */
  decky: DeckyInfo | null;
};

/** Decky takes it without a terminal or a password. */
const goesInByItself = (d: DeckyInfo) => d.direct || d.api;

/** `a` is a later version than `b`, as the backend sees it (core::selfinstall::newer): 1.2.0 > 1.2.0-rc.2 > 1.1.9. */
function later(a: string, b: string): boolean {
  const order = (x: string, y: string) => x.localeCompare(y, "en", { numeric: true });
  const [[an, ap], [bn, bp]] = [a, b].map((v) => v.split(/-(.*)/s));
  return (order(an, bn) || (ap && bp ? order(ap, bp) : Number(!ap) - Number(!bp))) > 0;
}

/**
 * The plugin's part of an update: from which version to which. With the
 * app's it comes along when it goes in by itself; alone, when it is older
 * than the one the app carries. `terminal`: one may open for it.
 */
export function pluginStep({ app, decky: d }: Newer, terminal = false): { from: string; to: string } | null {
  if (!d || d.installed == null) return null;
  if (app?.version) return !app.byHand && goesInByItself(d) && later(app.version, d.installed) ? { from: d.installed, to: app.version } : null;
  return !d.current && (terminal ? deckyCanInstall(d) : goesInByItself(d)) ? { from: d.installed, to: d.bundled } : null;
}

/** The first look, a moment after the view opened; again while nobody answers (no network yet); then now and then. */
const FIRST_MS = 4_000;
const AGAIN_MS = [30_000, 120_000, 600_000];
const EVERY_MS = 6 * 3600_000;
/** An answer that takes longer comes later by itself. */
const PATIENCE_MS = 10_000;

/** What came of a look: `error` when nobody could say whether there is a newer Ludonimbus. */
export type Looked = { newer: Newer; current: string | null; error: string | null };

/** The plugin being put in after an update (`afterUpdate`): a look waits for it. */
let following: Promise<void> = Promise.resolve();

/** Looks by itself while `on` (the window shows). `look` looks now. */
export function useUpdates(on: boolean): { newer: Newer; look: () => Promise<Looked> } {
  const [newer, setNewer] = useState<Newer>({ app: null, decky: null });
  const now = useRef(newer);
  const began = useRef(0);
  // Looks since one got an answer about the app.
  const tries = useRef(0);
  const put = useCallback((x: Partial<Newer>) => setNewer((now.current = { ...now.current, ...x })), []);

  const look = useCallback(async () => {
    began.current = Date.now();
    tries.current += 1;
    await following;
    const found: Partial<Newer> = {};
    const out: Looked = { newer: now.current, current: null, error: null };
    const app = api.checkUpdate().then(
      (u) => {
        tries.current = 0;
        out.current = u.current;
        found.app = u.available ? u : null;
      },
      (e) => {
        out.error = errorText(e);
      },
    );
    const decky = api.handheldInfo().then(
      (i) => {
        found.decky = i.decky;
      },
      () => undefined,
    );
    // Both at once: the plugin alone is known long before the app, which would bring a newer one.
    let all = false;
    const both = Promise.all([app, decky]).then(() => {
      all = true;
      put(found);
    });
    await Promise.race([both, new Promise((r) => setTimeout(r, PATIENCE_MS))]);
    if (!all) put(found);
    out.newer = now.current;
    return out;
  }, [put]);

  // The plugin was put in from somewhere else in the app, or maybe in a terminal, which the window comes back from.
  useEffect(() => {
    const again = () =>
      void api.handheldInfo().then(
        (i) => put({ decky: i.decky }),
        () => undefined,
      );
    const back = () => now.current.decky && pluginStep({ app: null, decky: now.current.decky }, true) && again();
    window.addEventListener(DECKY_PUT_IN, again);
    window.addEventListener("focus", back);
    return () => {
      window.removeEventListener(DECKY_PUT_IN, again);
      window.removeEventListener("focus", back);
    };
  }, [put]);

  useEffect(() => {
    if (!on) return;
    let id = 0;
    const next = () => {
      const wait = tries.current > 0 ? (AGAIN_MS[tries.current - 1] ?? EVERY_MS) : EVERY_MS;
      id = window.setTimeout(run, Math.max(1_000, began.current + wait - Date.now()));
    };
    const run = () => void look().then(() => id >= 0 && next());
    if (began.current === 0) id = window.setTimeout(run, FIRST_MS);
    else next();
    return () => {
      clearTimeout(id);
      id = -1;
    };
  }, [on, look]);

  return { newer, look };
}

let followed = false;

/** The plugin taking longer than this: that the app was updated is said first. */
const TOGETHER_MS = 8_000;

/** The first start after an update was installed from here: the plugin follows, and it says so. */
export function afterUpdate(version: string, ui: ReturnType<typeof useUi>) {
  if (followed) return;
  followed = true;
  let said = false;
  const say = () => {
    if (!said) ui.toast(msg().update.done(version));
    said = true;
  };
  following = (async () => {
    const d = await api.handheldInfo().then(
      (i) => i.decky,
      () => null,
    );
    if (!d || d.installed == null || d.current || !goesInByItself(d)) return say();
    const id = setTimeout(say, TOGETHER_MS);
    const done = await api.deckyInstall().then(
      (r) => () => deckyDone(r, ui, d.bundled),
      (e) => () => ui.toast(errorText(e), "bad"),
    );
    clearTimeout(id);
    say();
    done();
  })();
}
