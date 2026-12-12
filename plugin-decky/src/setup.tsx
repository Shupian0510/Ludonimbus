// Getting started from inside Steam. The plugin is only a panel: where the
// Ludonimbus app isn't on the device (the plugin came from a plugin store or
// a ZIP, or the app was deleted), it says so, and downloads and installs it,
// or has DroidDeck import it (main.py's `_Install`). That goes on with the
// menu closed; how it ended is said (say.tsx). Then, while no cloud is
// connected, it opens Ludonimbus's own screen, which is where one is (API 13).
import { callable } from "@decky/api";
import { ButtonItem, Navigation, PanelSection, PanelSectionRow, ProgressBar } from "@decky/ui";
import { useEffect, useState } from "react";
import { currentAccount, pointShortcut, type Call } from "./hands";
import type { About, Text } from "./index";
import type { Message } from "./say";

/** How far installing is, as main.py says it. */
export interface Progress {
  step: "idle" | "download" | "check" | "install" | "start" | "done" | "failed";
  version: string;
  done: number;
  total: number;
  error: string;
  detail: string;
}

const installApp = callable<[lang: string], Progress>("install_app");
const installState = callable<[], Progress>("install_state");
const cancelInstall = callable<[], Progress>("cancel_install");

const ASK_MS = 700;
/** How to install it by hand. */
const GUIDE = { "zh-CN": "https://shupian0510.github.io/Ludonimbus/guide/install.html", en: "https://shupian0510.github.io/Ludonimbus/en/guide/install.html" };

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** It is being installed now. */
export const installing = (p: Progress) => p.step === "download" || p.step === "check" || p.step === "install" || p.step === "start";

// One for the whole plugin: it goes on, and ends, while the panel isn't there.
let now: Progress = { step: "idle", version: "", done: 0, total: 0, error: "", detail: "" };
const views = new Set<(p: Progress) => void>();
let following = false;
let gone = false;
let ended: (p: Progress) => void = () => undefined;

function show(p: Progress) {
  now = p;
  views.forEach((view) => view(p));
}

/** Ask how far it is until it has ended. */
async function follow() {
  if (following) return;
  following = true;
  while (!gone) {
    const p = await installState().catch(() => null);
    if (p) show(p);
    if (p && !installing(p)) {
      if (p.step !== "idle") ended(p);
      break;
    }
    await sleep(ASK_MS);
  }
  following = false;
}

/** While the plugin is loaded: `then` hears how installing ended (done or failed). One that was going on before Steam's page was loaded anew is followed again. */
export function watchInstall(then: (p: Progress) => void): () => void {
  ended = then;
  gone = false;
  installState().then(
    (p) => {
      if (!installing(p)) return;
      show(p);
      void follow();
    },
    () => undefined,
  );
  return () => void (gone = true);
}

/**
 * How far installing is, kept up to date while this is shown. When it is done,
 * `load` reads what the panel shows from then on: until it has, Ludonimbus is
 * still starting.
 */
export function useInstall(load: () => Promise<void>): Progress {
  const [p, setP] = useState(now);
  const [read, setRead] = useState<Progress | null>(null);
  useEffect(() => {
    setP(now);
    views.add(setP);
    return () => void views.delete(setP);
  }, []);
  useEffect(() => {
    if (p.step === "done") void load().then(() => setRead(p), () => setRead(p));
  }, [p, load]);
  return p.step === "done" && read !== p ? { ...p, step: "start" } : p;
}

/** Why it wasn't installed. */
export function whyNot(t: Text, p: Progress): string {
  return (t.setup.failed[p.error] ?? t.setup.failed.failed)(p.detail);
}

const mb = (n: number) => Math.round(n / 1024 / 1024);

/** Where Ludonimbus isn't installed. */
export function Setup({ t, lang, p, here }: { t: Text; lang: string; p: Progress; here: About }) {
  const s = t.setup;
  if (!here.installs) {
    return (
      <PanelSection>
        <PanelSectionRow>{s.missing}</PanelSectionRow>
        <PanelSectionRow>{s.droiddeck}</PanelSectionRow>
      </PanelSection>
    );
  }
  if (installing(p)) {
    const loading = p.step === "download";
    const said = loading ? s.download : p.step === "check" ? s.check : p.step === "install" ? s.install : t.starting;
    const far = loading && p.total > 0;
    return (
      <PanelSection>
        <PanelSectionRow>
          <div style={{ display: "flex", justifyContent: "space-between", marginBottom: "8px" }}>
            <span>{said}</span>
            {far && <span>{`${mb(p.done)} / ${mb(p.total)} MB`}</span>}
          </div>
          {ProgressBar && <ProgressBar focusable={false} indeterminate={!far} nProgress={far ? (100 * p.done) / p.total : undefined} />}
        </PanelSectionRow>
        {loading && (
          <PanelSectionRow>
            <ButtonItem layout="below" description={s.background} onClick={() => void cancelInstall().then(show, () => undefined)}>
              {t.cancel}
            </ButtonItem>
          </PanelSectionRow>
        )}
      </PanelSection>
    );
  }
  const failed = p.step === "failed";
  const install = async () => {
    const r = await installApp(lang).catch((e) => ({ ...now, step: "failed" as const, error: "failed", detail: String(e) }));
    show(r);
    if (installing(r)) void follow();
  };
  return (
    <PanelSection>
      <PanelSectionRow>{failed ? whyNot(t, p) : s.missing}</PanelSectionRow>
      <PanelSectionRow>
        <ButtonItem layout="below" description={`${s.from} · ${t.plugin(here.version)}`} onClick={() => void install()}>
          {failed ? s.again : s.get}
        </ButtonItem>
      </PanelSectionRow>
      {failed && (
        <PanelSectionRow>
          <ButtonItem layout="below" onClick={() => Navigation.NavigateToExternalWeb(`${GUIDE[lang === "zh-CN" ? "zh-CN" : "en"]}#${here.droiddeck ? "droiddeck" : "linux"}`)}>
            {s.byHand}
          </ButtonItem>
        </PanelSectionRow>
      )}
    </PanelSection>
  );
}

/**
 * Ludonimbus's own screen, opened in Steam like a game, where the controller
 * works in it: its shortcut, which the app has this plugin add when there is
 * none. Why it couldn't be, or `null`.
 */
async function openLudonimbus(call: Call): Promise<string | null> {
  const r = await call("POST", `/v1/steam/ludonimbus?account=${await currentAccount()}`);
  const appid = Number(r.body?.appid);
  if (!r.ok || !appid) return String(r.body?.error ?? r.status);
  // Steam knows a shortcut added just now a moment later.
  const store = (window as any).appStore;
  for (let i = 0; i < 20 && store?.GetAppOverviewByAppID && !store.GetAppOverviewByAppID(appid); i++) await sleep(250);
  // It starts a file that is gone: Ludonimbus was deleted, and installed again elsewhere.
  if (r.body.target) await pointShortcut(appid, r.body.target);
  Navigation.CloseSideMenus();
  // Steam starts games by a number of 64 bits: a shortcut's has its app id in the upper half.
  const game = (BigInt(appid) << BigInt(32)) | BigInt(0x02000000);
  (window as any).SteamClient.Apps.RunGame(game.toString(), "", -1, 100);
  return null;
}

/** No cloud is connected yet: that is done in Ludonimbus itself. */
export function NoCloud({ t, call, tell }: { t: Text; call: Call; tell: (m: Message) => void }) {
  const [opening, setOpening] = useState(false);
  const open = async () => {
    setOpening(true);
    const why = await openLudonimbus(call).catch((e) => String(e));
    setOpening(false);
    if (why) tell({ text: why });
  };
  return (
    <PanelSection>
      <PanelSectionRow>{t.setup.noCloud}</PanelSectionRow>
      <PanelSectionRow>
        <ButtonItem layout="below" disabled={opening} onClick={() => void open()}>
          {opening ? t.setup.opening : t.setup.open}
        </ButtonItem>
      </PanelSectionRow>
    </PanelSection>
  );
}
