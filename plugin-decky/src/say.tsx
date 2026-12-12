// What the plugin tells and asks the user, in Steam's own dialogs: in the
// middle and large enough to read on a handheld, where Steam's notices in the
// corner aren't. Game Mode shows a dialog over a running game as well, so a
// game that is being played isn't interrupted: while one runs and the panel
// isn't open, it is such a notice, and pressing that opens the panel.
import { toaster } from "@decky/api";
import { ConfirmModal, Navigation, QuickAccessTab, Router, showModal } from "@decky/ui";
import { type ReactElement, useEffect, useState } from "react";
import { FaCloud } from "react-icons/fa";

export interface Message {
  /** The game it is about; empty for none. */
  title?: string;
  text: string;
  /** What to do about it, on a second button. */
  act?: { label: string; run: () => void };
}

type Words = { gotIt: string; openPanel: string };

/** The games Steam runs now, as Steam lists them; `null` when this Steam doesn't say (API 12). */
export function runningApps(): number[] | null {
  try {
    const router = Router as any;
    const list = router?.RunningApps;
    if (list && typeof list.length === "number") return Array.from(list as ArrayLike<any>, (a) => Number(a?.appid)).filter((id) => id > 0);
    if (router && "MainRunningApp" in router) return router.MainRunningApp?.appid ? [Number(router.MainRunningApp.appid)] : [];
  } catch {
    /* Steam isn't ready */
  }
  return null;
}

export function openPanel() {
  try {
    // This panel rather than Decky's list of plugins, where its state can be reached.
    (window as any).DeckyPluginLoader?.deckyState?.setActivePlugin?.("Ludonimbus");
  } catch {
    /* the list, then */
  }
  try {
    Navigation.OpenQuickAccessMenu(QuickAccessTab.Decky);
  } catch {
    /* this Steam has no such menu */
  }
}

/** Whether the panel is open (its `Panel` says so). */
let panel = false;
export function usePanelOpen(open: boolean) {
  useEffect(() => {
    panel = open;
    return () => void (panel = false);
  }, [open]);
}

/** What a dialog says: line by line, and a little larger than Steam's own text. */
export const lines = (text: string) => <div style={{ fontSize: "18px", lineHeight: 1.5, whiteSpace: "pre-line", overflowWrap: "anywhere" }}>{text}</div>;

/** When a question of the panel's was last answered. */
let answered = 0;

/** Ask something from the panel. Steam closes it for a dialog, and opens it again after it. */
export function ask(dialog: ReactElement) {
  showModal(dialog, undefined, { strTitle: "Ludonimbus", bHideMainWindowForPopouts: false, fnOnClose: () => void (answered = Date.now()) });
}

/** The user has the panel before them, or is about to again. */
const inPanel = () => panel || Date.now() - answered < 1000;

// One dialog for everything said while it is open.
let said: Message[] = [];
let more: (() => void) | null = null;
/** When it was opened: one that isn't there soon after never came. */
let asked = 0;

/** `look`: offers the panel, where it wasn't open and there is nothing better to offer. */
function Said({ words, look, closeModal }: { words: () => Words; look: boolean; closeModal?: () => void }) {
  const [all, setAll] = useState(said);
  useEffect(() => {
    more = () => setAll([...said]);
    more();
    return () => {
      more = null;
      said = [];
    };
  }, []);
  const one = all.length === 1 ? all[0] : null;
  const w = words();
  const act = one?.act ?? (look ? { label: w.openPanel, run: openPanel } : null);
  return (
    <ConfirmModal
      strTitle={one?.title || "Ludonimbus"}
      strDescription={
        <div style={{ display: "flex", flexDirection: "column", gap: "14px" }}>
          {all.map((m, i) => (
            <div key={i}>
              {!one && m.title && <div style={{ fontSize: "18px", fontWeight: 700 }}>{m.title}</div>}
              {lines(m.text)}
            </div>
          ))}
        </div>
      }
      strOKButtonText={w.gotIt}
      closeModal={closeModal}
      // B only closes it, unlike the second button.
      {...(act ? { strCancelButtonText: act.label, onCancel: act.run, onGamepadCancel: () => undefined } : { bAlertDialog: true })}
    />
  );
}

/** Tell the user something. `words`: the buttons, in the language the app has by then. */
export function say(m: Message, words: () => Words) {
  if (!m.text) return;
  if (said.length > 0 && (more || Date.now() - asked < 3000)) {
    said.push(m);
    more?.();
    return;
  }
  if (inPanel() || runningApps()?.length === 0) {
    said = [m];
    asked = Date.now();
    try {
      showModal(<Said words={words} look={!inPanel()} />);
      return;
    } catch {
      said = [];
    }
  }
  toaster.toast({ title: m.title || "Ludonimbus", body: m.text, icon: <FaCloud />, duration: 8000, onClick: openPanel });
}
