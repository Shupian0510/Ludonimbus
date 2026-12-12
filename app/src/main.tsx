import React, { useEffect, useRef, useState } from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/inter";
import { type ActivityHandle, startActivity } from "./activity";
import { api, LaunchInfo, PlatformMark, PromptRequest } from "./api";
import App from "./App";
import type { NxInboxNews } from "./bindings";
import { AchievementToast } from "./components/Achievements";
import { UiProvider, useUi } from "./components/ui";
import { afterUpdate } from "./components/updates";
import { Handheld } from "./handheld/Handheld";
import { Prompt } from "./handheld/Prompt";
import { asPref, I18nProvider, LangPref, msg } from "./i18n";
import { nxInbox, setNxInbox } from "./nxInbox";
import { useTauriEvent } from "./useTauriEvent";
import "./styles.css";
import "./overlays.css";
import "./theme.css";
import "./flow.css";
import "./organize.css";

/** The handheld view and the launch questions are zoomed to the screen (handheld.rs). */
function useHandheldZoom(on: boolean) {
  useEffect(() => {
    api.handheldZoom(on).catch(() => undefined);
  }, [on]);
}

/**
 * The Switches' inboxes, in either view (nxInbox.ts): while backups are being
 * taken in, the desktop's activity line; then a message with what came of it.
 */
function useNxInboxNews() {
  const ui = useUi();
  const working = useRef<ActivityHandle | null>(null);
  useTauriEvent<NxInboxNews>("nx-inbox", (n) => {
    const before = nxInbox();
    setNxInbox(n);
    const m = msg().nx;
    if (n.taking) {
      working.current ??= startActivity(m.inboxActivity, { detail: n.device ?? undefined });
      return;
    }
    working.current?.end();
    working.current = null;
    if (n.error) ui.toast(m.inboxFailed(n.error), "bad");
    else if (n.taken > 0) ui.toast(m.inboxTaken(n.taken, n.device), "ok");
    else if (n.refused === 0 && before?.taking && before.waiting === 0) ui.toast(m.inboxNothing, "info");
    if (n.refused > 0) ui.toast(m.inboxRefused(n.refused), "warn");
  });
}

/** The desktop view or the handheld view (the window can switch between them). */
function Shell({ start, installed, updated }: { start: "desktop" | "handheld"; installed: boolean; updated: string | null }) {
  const [view, setView] = useState(start);
  useHandheldZoom(view === "handheld");
  useNxInboxNews();
  // Linux: the AppImage that was opened just installed itself and started this copy.
  const ui = useUi();
  useEffect(() => {
    if (installed) ui.note(msg().update.installedHere);
  }, [installed, ui]);
  // An update was installed in the app and started this one.
  useEffect(() => {
    if (updated) afterUpdate(updated, ui);
  }, [updated, ui]);
  // Opened again from the Xbox full screen experience or Steam Big Picture.
  useTauriEvent("show-handheld", () => setView("handheld"));
  // Every way into the big screen goes full screen (the sidebar's, a second
  // start from a controller interface, a start in it): the way back to the
  // desktop view leaves it, or the window stays full screen with no way to
  // make it smaller.
  if (view === "handheld")
    return (
      <Handheld
        onDesktop={() => {
          api.setFullscreen(false).catch(() => undefined);
          setView("desktop");
        }}
      />
    );
  return (
    <App
      onHandheld={() => {
        api.setFullscreen(true).catch(() => undefined);
        setView("handheld");
      }}
    />
  );
}

function Question({ request, platforms }: { request: PromptRequest; platforms: Record<string, PlatformMark> }) {
  // Full screen it is zoomed to the screen; a window on the desktop isn't.
  useHandheldZoom(!request.dialog);
  return <Prompt request={request} platforms={platforms} />;
}

function render(lang: LangPref, launch: LaunchInfo) {
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <I18nProvider initial={lang}>
        <UiProvider>{launch.mode === "prompt" && launch.prompt ? <Question request={launch.prompt} platforms={launch.platforms ?? {}} /> : <Shell start={launch.mode === "handheld" ? "handheld" : "desktop"} installed={!!launch.installed} updated={launch.updated ?? null} />}</UiProvider>
      </I18nProvider>
    </React.StrictMode>,
  );
}

// index.html?toast: the small achievement popup window (achievements.rs).
const toastWindow = new URLSearchParams(location.search).has("toast");

if (toastWindow) {
  ReactDOM.createRoot(document.getElementById("root")!).render(<AchievementToast />);
} else {
  // Read the saved language first so the window never flashes the other one.
  const desktop: LaunchInfo = { mode: "desktop", prompt: null, platforms: {}, installed: false, updated: null };
  Promise.all([api.language().then(asPref, () => "system" as LangPref), api.launchMode().catch(() => desktop)]).then(([lang, launch]) =>
    render(lang, launch),
  );
}
