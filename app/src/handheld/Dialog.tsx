// A full-screen dialog run with the controller: its buttons are pressed with
// A when highlighted, or with their own button (B closes).
import { useEffect } from "react";
import { type Button, focusFirst, Glyph, useButtons, useHighlightHere } from "./nav";

export type DialogButton = { b: Button; label: string; onPress: () => void; disabled?: boolean };

export function Dialog({
  title,
  children,
  buttons,
  onClose,
}: {
  title: string;
  children?: React.ReactNode;
  buttons: DialogButton[];
  onClose: () => void;
}) {
  useHighlightHere();
  // Focus the first button again once it can be pressed (e.g. after loading).
  const ready = buttons.map((x) => (x.disabled ? 0 : 1)).join("");
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [ready]);
  const by = (b: Button) => buttons.find((x) => x.b === b && !x.disabled)?.onPress;
  useButtons({ b: by("b") ?? onClose, x: by("x"), y: by("y"), lb: by("lb"), rb: by("rb"), start: by("start") ?? onClose });
  return (
    <div className="hh-dialog-back" data-nav-scope>
      <div className="hh-dialog">
        <h2>{title}</h2>
        {children}
        {buttons.length > 0 && (
          <div className="hh-dialog-buttons">
            {buttons.map((x, i) => (
              <button key={x.label} data-nav data-autofocus={i === 0 || undefined} disabled={x.disabled} onClick={x.onPress}>
                <Glyph b={x.b} /> {x.label}
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
