// The window's own title bar (docs/ui-design.md §3): the main window has no
// system one (tauri.conf.json `decorations: false`), so its buttons are drawn
// here, Windows style, and the strip they sit in moves the window (Tauri's
// `data-tauri-drag-region`; a double click maximizes). The top of the
// sidebar moves it too. The system still resizes the window at its edges and
// snaps it when it is dragged to a screen edge (or with Win+Z).
//
// The strip is a row of its own above the scrolling page, and dialogs and
// drawers start below it (`--titlebar-h`), so the buttons stay usable over
// them, as a system title bar would.
import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, inTauri } from "../api";
import { useT } from "../i18n";

const current = () => (inTauri ? getCurrentWindow() : null);

/** The glyphs, drawn at 10 px like the system's. */
const GLYPHS = {
  minimize: <path d="M0 5.5h10" />,
  maximize: <rect x="0.5" y="0.5" width="9" height="9" />,
  restore: (
    <>
      <rect x="0.5" y="2.5" width="7" height="7" />
      <path d="M2.5 2.5V0.5h7v7h-2" />
    </>
  ),
  close: <path d="M0.5 0.5l9 9M9.5 0.5l-9 9" />,
};

function Glyph({ name }: { name: keyof typeof GLYPHS }) {
  return (
    <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1" aria-hidden>
      {GLYPHS[name]}
    </svg>
  );
}

/** Minimize, maximize / restore and close; only close for a question window. */
export function WindowControls({ closeOnly = false }: { closeOnly?: boolean }) {
  const t = useT();
  const w = t.windowChrome;
  const [max, setMax] = useState(false);
  // Full screen (left from the big screen) shows as maximized, and the button takes it back to a window.
  const [full, setFull] = useState(false);
  useEffect(() => {
    const win = current();
    if (!win || closeOnly) return;
    const read = () =>
      Promise.all([win.isMaximized(), win.isFullscreen()]).then(
        ([m, f]) => {
          setMax(m || f);
          setFull(f);
        },
        () => undefined,
      );
    read();
    const off = win.onResized(read);
    return () => {
      off.then((f) => f()).catch(() => undefined);
    };
  }, [closeOnly]);
  const restore = () => {
    if (full) api.setFullscreen(false).catch(() => undefined);
    else void current()?.toggleMaximize();
  };
  const button = (name: keyof typeof GLYPHS, label: string, onClick: () => void, extra = "") => (
    <button type="button" className={`wc-btn${extra}`} aria-label={label} title={label} onClick={onClick}>
      <Glyph name={name} />
    </button>
  );
  return (
    <div className="window-controls">
      {!closeOnly && button("minimize", w.minimize, () => void current()?.minimize())}
      {!closeOnly && button(max ? "restore" : "maximize", max ? w.restore : w.maximize, restore)}
      {button("close", w.close, () => void current()?.close(), " wc-close")}
    </div>
  );
}

/** The strip above the page column: moves the window and holds its buttons. */
export function TitleBar() {
  useEffect(() => {
    document.documentElement.classList.add("custom-chrome");
    return () => document.documentElement.classList.remove("custom-chrome");
  }, []);
  return (
    <div className="titlebar" data-tauri-drag-region>
      <WindowControls />
    </div>
  );
}
