// The Switches' inboxes (core consoles.rs, app nx.rs): backups a Switch put in
// the cloud by itself while it couldn't reach this PC, waiting for the PC to
// take them into the save library. What the app last said of them
// (`nx-inbox`): the library's notice while they wait or are being taken in,
// and a toast with what came of it (main.tsx, in either view).
import { useEffect, useSyncExternalStore } from "react";
import { api } from "./api";
import type { NxInboxNews } from "./bindings";

let news: NxInboxNews | null = null;
let asked = false;
const listeners = new Set<() => void>();

export function setNxInbox(n: NxInboxNews | null) {
  news = n;
  listeners.forEach((f) => f());
}

export function nxInbox(): NxInboxNews | null {
  return news;
}

/** The last word on the inboxes (asked of the app once, for a window opened after it was said). */
export function useNxInbox(): NxInboxNews | null {
  useEffect(() => {
    if (asked) return;
    asked = true;
    api.nxInboxNews().then(
      (n) => {
        if (n && !news) setNxInbox(n);
      },
      () => undefined,
    );
  }, []);
  return useSyncExternalStore(
    (f) => {
      listeners.add(f);
      return () => listeners.delete(f);
    },
    () => news,
  );
}
