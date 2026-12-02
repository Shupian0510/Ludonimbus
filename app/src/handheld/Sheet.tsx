// Big screen: a short list over the page, from the right (a game's options,
// the library's filter and order): A picks, B closes. And a yes-or-no
// question as a big-screen dialog, for the few things that ask first.
import { Fragment, ReactNode, useCallback, useEffect, useState } from "react";
import { errorText } from "../api";
import { Icon } from "../components/ui";
import { msg } from "../i18n";
import { Dialog } from "./Dialog";
import { focusFirst, useButtons } from "./nav";

export type SheetItem = {
  label: string;
  /** A second line: the value now, or what it does. */
  sub?: string;
  icon?: string;
  /** Picked now (a check at the end). */
  on?: boolean;
  danger?: boolean;
  disabled?: boolean;
  /** A line before it: the end of a group. */
  gap?: boolean;
  onPress: () => void;
};

export function Sheet({ title, items, onClose, children }: { title: string; items: SheetItem[]; onClose: () => void; children?: ReactNode }) {
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, []);
  // B, Start or the button that opened it (X) close it.
  useButtons({ b: onClose, start: onClose, x: onClose });
  return (
    <div className="hh-sheet-back" data-nav-scope onClick={onClose}>
      <div className="hh-sheet" role="dialog" aria-label={title} onClick={(e) => e.stopPropagation()}>
        <h2>{title}</h2>
        {children}
        {items.map((it, i) => (
          <Fragment key={`${i}:${it.label}`}>
            {it.gap && <hr />}
            <button
              data-nav
              data-autofocus={i === 0 || undefined}
              disabled={it.disabled}
              className={`hh-sheet-item${it.on ? " on" : ""}${it.danger ? " danger" : ""}`}
              onClick={it.onPress}
            >
              {it.icon && <Icon name={it.icon} size={24} />}
              <span className="k">
                {it.label}
                {it.sub && <small>{it.sub}</small>}
              </span>
              {it.on && <Icon name="check" size={22} />}
            </button>
          </Fragment>
        ))}
      </div>
    </div>
  );
}

export type Question = { title: string; text?: string; confirm: string };

/**
 * `ask(question)` shows a big-screen dialog and resolves true on its
 * button, false on B. Render `dialog` in the page.
 */
export function useAsk(): { ask: (q: Question) => Promise<boolean>; dialog: ReactNode } {
  const [q, setQ] = useState<(Question & { resolve: (v: boolean) => void }) | null>(null);
  const ask = useCallback((x: Question) => new Promise<boolean>((resolve) => setQ({ ...x, resolve })), []);
  const done = (v: boolean) => {
    q?.resolve(v);
    setQ(null);
  };
  const dialog = q ? (
    <Dialog
      title={q.title}
      onClose={() => done(false)}
      buttons={[
        { b: "a", label: q.confirm, onPress: () => done(true) },
        { b: "b", label: msg().handheld.cancel, onPress: () => done(false) },
      ]}
    >
      {q.text && <p>{q.text}</p>}
    </Dialog>
  ) : null;
  return { ask, dialog };
}

/**
 * A change to Steam's files needs Steam closed unless the Steam plugin makes
 * it live: tried as it is first, then asked once and done with Steam closed
 * (Ludonimbus closes and reopens it). `null`: the user said no.
 */
export async function withSteamClosedAsk<T>(ask: (q: Question) => Promise<boolean>, f: (closeSteam: boolean) => Promise<T>): Promise<T | null> {
  try {
    return await f(false);
  } catch (e) {
    if (!errorText(e).includes("STEAM_RUNNING")) throw e;
    const m = msg().steamAction;
    if (!(await ask({ title: m.title, text: m.text, confirm: m.confirm }))) return null;
    return await f(true);
  }
}
