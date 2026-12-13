// The big screen's own keyboard (the 1.0 backlog, item 5): for searching,
// naming and the cloud's addresses and passwords with a controller, where no
// system keyboard comes up. Keys move with the d-pad like everything else;
// A types the key, B deletes the last character (or closes when there is
// nothing to delete), X types a space, LB switches capitals, RB the symbols
// (@ / _ … for addresses, e-mails and passwords), Y and Start finish. A
// password is shown as dots until "Show". A physical keyboard (or Steam's,
// Steam + X) types into the field too.
import { useEffect, useRef, useState } from "react";
import { useT } from "../i18n";
import { focusFirst, Hints, useButtons } from "./nav";

const LETTERS = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm-.:"];
const SYMBOLS = ["1234567890", "@#$%&*()!?", "/\\_-+=:;'\"", "<>[]{}|~,."];

export function Keyboard({
  title,
  value,
  onChange,
  onDone,
  onCancel,
  secret = false,
  placeholder,
  problem,
}: {
  title: string;
  value: string;
  /** Every change, as typed (a search filters while typing). */
  onChange: (v: string) => void;
  onDone: (v: string) => void;
  onCancel: () => void;
  /** A password: dots until "Show". */
  secret?: boolean;
  placeholder?: string;
  /** Why this text can't be taken, said under it; it isn't done until it can be. */
  problem?: (v: string) => string | null;
}) {
  const t = useT();
  const k = t.handheld.keyboard;
  const [text, setText] = useState(value);
  // The text so far: presses closer together than a render each build on the last.
  const now = useRef(value);
  const [shift, setShift] = useState(false);
  const [symbols, setSymbols] = useState(false);
  const [shown, setShown] = useState(false);
  const put = (v: string) => {
    now.current = v;
    setText(v);
    onChange(v);
  };
  const add = (s: string) => put(now.current + s);
  const back = () => put(now.current.slice(0, -1));
  const wrong = (v: string) => (v.trim() && problem?.(v)) || null;
  const done = () => {
    if (!wrong(now.current)) onDone(now.current);
  };
  const bad = wrong(text);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, []);
  useButtons({
    b: () => (now.current ? back() : onCancel()),
    x: () => add(" "),
    y: done,
    start: done,
    lb: () => setShift((s) => !s),
    rb: () => setSymbols((s) => !s),
  });
  const rows = symbols ? SYMBOLS : LETTERS;
  return (
    <div className="hh-dialog-back hh-keyboard" data-nav-scope role="dialog" aria-label={title}>
      <div className="hh-dialog hh-keyboard-box">
        <h2>{title}</h2>
        <input
          className="hh-keyboard-field"
          type={secret && !shown ? "password" : "text"}
          value={text}
          placeholder={placeholder}
          onChange={(e) => put(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && done()}
          aria-label={title}
          aria-invalid={!!bad}
          autoComplete="off"
          spellCheck={false}
        />
        {problem && (
          <p className="hh-keyboard-bad" aria-live="polite">
            {bad}
          </p>
        )}
        <div className="hh-keys">
          {rows.map((row, i) => (
            <div key={i} className="hh-key-row">
              {[...row].map((c, j) => {
                const ch = shift && !symbols ? c.toUpperCase() : c;
                return (
                  <button key={`${i}-${j}`} data-nav data-autofocus={i === 1 && j === 0 ? "" : undefined} className="hh-key" onClick={() => add(ch)}>
                    {ch}
                  </button>
                );
              })}
            </div>
          ))}
          <div className="hh-key-row">
            <button data-nav className="hh-key wide" onClick={() => setShift((s) => !s)} aria-pressed={shift} disabled={symbols}>
              {k.shift}
            </button>
            <button data-nav className="hh-key wide" onClick={() => setSymbols((s) => !s)} aria-pressed={symbols}>
              {symbols ? k.letters : k.symbols}
            </button>
            <button data-nav className="hh-key wider" onClick={() => add(" ")}>
              {k.space}
            </button>
            <button data-nav className="hh-key wide" onClick={back}>
              {k.delete}
            </button>
            {secret && (
              <button data-nav className="hh-key wide" onClick={() => setShown((s) => !s)} aria-pressed={shown}>
                {shown ? k.hide : k.show}
              </button>
            )}
            <button data-nav className="hh-key wide primary" onClick={done}>
              {k.done}
            </button>
          </div>
        </div>
        <Hints
          items={[
            ["a", k.type],
            ["b", text ? k.delete : t.handheld.back],
            ["x", k.space],
            ["lb", k.shift],
            ["rb", symbols ? k.letters : k.symbols],
            ["y", k.done],
          ]}
        />
      </div>
    </div>
  );
}
