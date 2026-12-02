// Tracks whether the desktop window is currently visible to the user.
// Combines the browser Page Visibility API with Tauri's explicit
// `window-visibility` event (emitted on tray hide / minimize / show_main) so
// hidden-to-tray windows reliably pause timers, polling, rAF loops, and CSS
// animations without touching background Rust sync threads.
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { api, inTauri } from "./api";

type Listener = (visible: boolean) => void;

let currentVisible = typeof document === "undefined" ? true : document.visibilityState !== "hidden";
let initialized = false;
const listeners = new Set<Listener>();

function applyVisible(next: boolean) {
  if (typeof document !== "undefined") {
    document.documentElement.classList.toggle("window-hidden", !next);
  }
  if (next === currentVisible) return;
  currentVisible = next;
  listeners.forEach((fn) => fn(next));
}

function init() {
  if (initialized || typeof document === "undefined") return;
  initialized = true;
  document.documentElement.classList.toggle("window-hidden", !currentVisible);

  const onDocVis = () => {
    if (document.visibilityState === "hidden") applyVisible(false);
    else if (!inTauri) applyVisible(true);
  };
  document.addEventListener("visibilitychange", onDocVis);

  if (inTauri) {
    api.windowVisible().then(applyVisible, () => undefined);
    listen<boolean>("window-visibility", (e) => applyVisible(!!e.payload)).catch(() => undefined);
  }
}

export function isWindowVisible(): boolean {
  init();
  return currentVisible;
}

export function subscribeWindowVisible(fn: Listener): () => void {
  init();
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

export function useWindowVisible(): boolean {
  const [visible, setVisible] = useState<boolean>(() => isWindowVisible());
  useEffect(() => {
    setVisible(isWindowVisible());
    return subscribeWindowVisible(setVisible);
  }, []);
  return visible;
}
