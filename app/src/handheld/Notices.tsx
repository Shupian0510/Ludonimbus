// Big screen: what the desktop says in a corner (`ui.toast`, `ui.note`), said
// in the middle and large: a handheld's screen is small and a TV far away.
// A result goes by itself and never stands in the way: A or B puts it away,
// any other button does what it always does and puts it away too. What went
// wrong, says what to do next or offers something (undo) stays until it is
// answered, over a dimmed page. What comes together shares one card.
import { useEffect, useRef } from "react";
import { Icon, type Toast, TOAST_ICON, useToasts } from "../components/ui";
import { useT } from "../i18n";
import { useWindowVisible } from "../useWindowVisible";
import { blip, Glyph, touchOnly, useButtonsFirst, useHighlightHere } from "./nav";

/** It waits for an answer instead of going by itself. */
const waits = (x: Toast) => x.tone === "warn" || x.tone === "bad" || !!x.note || !!x.action;

/** Said within this many ms of each other: about the same thing, so they share the card. */
const TOGETHER_MS = 600;

/** A press this soon after it came was meant for the page, not for an answer. */
const TOO_SOON_MS = 350;

/** How long reading it takes, without hurry. A Chinese character says about as much as two or three letters. */
const readingMs = (text: string) => Math.min(10_000, Math.max(3_000, 1_800 + [...text].reduce((n, c) => n + (c > "⹿" ? 100 : 42), 0)));

/** In the big screen's root, after everything else: the highlight goes to the last dialog in the page. */
export function Notices() {
  const { toasts, dismiss } = useToasts();
  const live = toasts.filter((x) => !x.leaving);
  // A result takes the place of the one before it.
  const last = live[live.length - 1];
  const old = live.filter((x) => x !== last && !waits(x) && last.at - x.at > TOGETHER_MS);
  useEffect(() => {
    for (const x of old) dismiss(x.id);
  });
  // On its way out the card still says what it said.
  const shown = live.length > 0 ? live.filter((x) => !old.includes(x)) : toasts;
  const once = shown.filter((x, i) => shown.findIndex((y) => y.text === x.text && y.tone === x.tone) === i);
  return (
    <div aria-live="polite">
      {once.length > 0 && <Card items={once} leaving={live.length === 0} onClose={() => live.forEach((x) => dismiss(x.id))} />}
    </div>
  );
}

function Card({ items, leaving, onClose }: { items: Toast[]; leaving: boolean; onClose: () => void }) {
  const h = useT().handheld;
  const visible = useWindowVisible();
  const wait = items.some(waits);
  const open = wait && !leaving;
  const ids = items.map((x) => x.id).join();
  const life = readingMs(items.map((x) => x.text).join(""));
  const offers = items.filter((x) => x.action);
  const take = (x: Toast) => {
    onClose();
    void x.action?.run();
  };

  useEffect(() => {
    if (wait || leaving || !visible) return;
    const id = setTimeout(onClose, life);
    return () => clearTimeout(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wait, leaving, visible, ids]);

  // A tap or click beside a result does what it always does, and puts it away; one on it goes to the card's own click.
  useEffect(() => {
    if (wait || leaving) return;
    const on = (e: PointerEvent) => !(e.target as Element).closest(".hh-notice") && onClose();
    window.addEventListener("pointerdown", on);
    return () => window.removeEventListener("pointerdown", on);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wait, leaving, ids]);

  useHighlightHere(open);
  const opened = useRef(0);
  useEffect(() => void (opened.current = performance.now()), [open]);

  useButtonsFirst((b) => {
    if (leaving) return false;
    if (wait && performance.now() - opened.current < TOO_SOON_MS) return true;
    if (b === "b" || (b === "a" && !wait)) {
      blip(b === "b" ? "back" : "press");
      onClose();
      return true;
    }
    if (!wait) {
      onClose();
      return false;
    }
    // A presses the highlighted button, and the directions move between the two.
    if (b === "a" || b === "up" || b === "down" || b === "left" || b === "right") return false;
    if (b === "x" && offers[0]) {
      blip("press");
      take(offers[0]);
    }
    return true;
  });

  return (
    <div className={`hh-notice-back${wait ? " wait" : ""}${leaving ? " leaving" : ""}`} data-nav-scope={open || undefined} onClick={open ? onClose : undefined}>
      <div className={`hh-notice${items.length > 1 ? " many" : ""}`} role={wait ? "alertdialog" : "status"} aria-modal={open || undefined} onClick={wait ? (e) => e.stopPropagation() : onClose}>
        <div className="hh-notice-list">
          {items.map((x) => (
            <div key={x.id} className={`hh-notice-item ${x.tone}`}>
              <span className="hh-notice-icon">
                <Icon name={TOAST_ICON[x.tone]} size={items.length > 1 ? 24 : 38} />
              </span>
              <p>{x.text}</p>
            </div>
          ))}
        </div>
        {wait ? (
          // On its way out they can't have the highlight: it goes back to the page.
          <div className="hh-dialog-buttons">
            <button data-nav={open || undefined} data-autofocus onClick={onClose}>
              <Glyph b="a" /> {h.gotIt}
            </button>
            {offers.map((x, i) => (
              <button key={x.id} data-nav={open || undefined} onClick={() => take(x)}>
                {i === 0 && <Glyph b="x" />} {x.action!.label}
              </button>
            ))}
          </div>
        ) : (
          <button className="hh-hint" {...touchOnly(() => undefined)}>
            <Glyph b="a" /> {h.gotIt}
          </button>
        )}
        {!wait && <i key={`${ids} ${visible}`} className="hh-notice-life" style={{ animationDuration: `${life}ms` }} />}
      </div>
    </div>
  );
}
