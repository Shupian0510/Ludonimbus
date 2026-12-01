// Listening to events from the Rust side, the one way every component does it.
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import { inTauri } from "./api";

/** The browser preview's events: the sample data (mock.ts) sends `name` as this window event. */
export const mockEventName = (name: string) => `ludonimbus-mock:${name}`;

/**
 * Calls `handler` with the payload of every `name` event while the component
 * is mounted. The handler can be a new function on every render: only a
 * change of `name` registers again. In the browser preview the events are
 * window events the sample data sends ([`mockEventName`]).
 *
 * `listen` resolves later than it is called, so a cleanup that runs first
 * (StrictMode, a quick unmount) unlistens as soon as it resolves instead of
 * leaving the listener behind.
 */
export function useTauriEvent<T>(name: string, handler: (payload: T) => void): void {
  const ref = useRef(handler);
  useEffect(() => {
    ref.current = handler;
  });
  useEffect(() => {
    if (!inTauri) {
      const on = (e: Event) => ref.current((e as CustomEvent<T>).detail);
      window.addEventListener(mockEventName(name), on);
      return () => window.removeEventListener(mockEventName(name), on);
    }
    let gone = false;
    let off: (() => void) | undefined;
    listen<T>(name, (e) => {
      if (!gone) ref.current(e.payload);
    }).then(
      (u) => {
        if (gone) u();
        else off = u;
      },
      () => undefined,
    );
    return () => {
      gone = true;
      off?.();
    };
  }, [name]);
}
