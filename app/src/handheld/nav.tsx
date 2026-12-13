// Controller navigation for the big screen (docs/archive/plan-phase5.md §1.1; the
// 1.0 backlog, item 5): the d-pad / left stick / arrow keys move the focus to
// the nearest focusable element in that direction, A / Enter presses it, B /
// Escape goes back, and the other buttons (X, Y, LB, RB, LT, RT, Start,
// Select) do what the current screen says. The right stick scrolls. Works with
// the Gamepad API (WebView2, WebKitGTK), with the controllers the app reads
// itself on Linux (pads.rs: a pad WebKitGTK maps only partly, like
// DroidDeck's, still has all its buttons) and with keys (Steam Input's
// desktop layout turns the controller into a keyboard). Touch and the mouse
// work too: the bar's sections and Back, the hints and the menu button press
// what the buttons would. Small sounds go with moving and pressing, unless
// turned off.
import { createContext, ReactNode, useContext, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { api } from "../api";
import type { Pad } from "../bindings";
import { useTauriEvent } from "../useTauriEvent";
import { isWindowVisible, subscribeWindowVisible } from "../useWindowVisible";
import { GLYPH_ART } from "./glyphs";

export type Button = "a" | "b" | "x" | "y" | "lb" | "rb" | "lt" | "rt" | "start" | "select";
export type Handlers = Partial<Record<Exclude<Button, "a">, () => void>>;

type Dir = "up" | "down" | "left" | "right";

/** Focusable elements in the topmost scope (an open dialog, else the page). */
function focusables(): HTMLElement[] {
  const scopes = document.querySelectorAll<HTMLElement>("[data-nav-scope]");
  const root: ParentNode = scopes.length ? scopes[scopes.length - 1] : document;
  return [...root.querySelectorAll<HTMLElement>("[data-nav]")].filter((e) => !(e as HTMLButtonElement).disabled && e.offsetParent !== null);
}

/**
 * The highlighted element carries `data-current`: the highlight must not
 * depend on the window having the system focus (Steam's overlay can take it).
 */
function mark(el: Element | null) {
  document.querySelectorAll("[data-current]").forEach((e) => e !== el && e.removeAttribute("data-current"));
  if (el?.hasAttribute("data-nav")) {
    el.setAttribute("data-current", "");
    window.dispatchEvent(new CustomEvent(HIGHLIGHT, { detail: el }));
  }
}

const HIGHLIGHT = "hh-highlight";

/**
 * The highlighted element's `attr` (the library's hero follows `data-card`,
 * Settings' panel `data-row`): from the highlight itself, not the system
 * focus, which a window in the background or Steam's overlay doesn't get.
 */
export function useHighlight(attr: string): string | null {
  const [v, setV] = useState<string | null>(null);
  useEffect(() => {
    const on = (e: Event) => {
      const k = ((e as CustomEvent<Element>).detail as Element | null)?.closest?.(`[${attr}]`)?.getAttribute(attr);
      if (k) setV(k);
    };
    window.addEventListener(HIGHLIGHT, on);
    return () => window.removeEventListener(HIGHLIGHT, on);
  }, [attr]);
  return v;
}

function current(list: HTMLElement[]): HTMLElement | null {
  const marked = document.querySelector<HTMLElement>("[data-current]");
  if (marked && list.includes(marked)) return marked;
  const active = document.activeElement as HTMLElement | null;
  return active && list.includes(active) ? active : null;
}

function focus(el: HTMLElement) {
  mark(el);
  el.focus({ preventScroll: true });
  el.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
}

/** Focus the element marked `data-autofocus`, else the first one. */
export function focusFirst() {
  const list = focusables();
  const el = list.find((e) => e.hasAttribute("data-autofocus")) ?? list[0];
  if (el) focus(el);
}

/**
 * For what opens over the page (a sheet, a dialog, a message that waits):
 * the highlight goes to it, and back where it was once it closes (to the
 * first element when that one is gone, or something else has opened over it).
 * Several that take each other's place use it once more around them all: the
 * highlight goes back where it was before the first.
 */
export function useHighlightHere(open = true) {
  useLayoutEffect(() => {
    if (!open) return;
    const before = document.querySelector<HTMLElement>("[data-current]");
    const id = requestAnimationFrame(focusFirst);
    return () => {
      cancelAnimationFrame(id);
      requestAnimationFrame(() => {
        const list = focusables();
        if (before && list.includes(before)) focus(before);
        else if (!current(list)) focusFirst();
      });
    };
  }, [open]);
}

function move(dir: Dir): boolean {
  const list = focusables();
  const cur = current(list);
  if (!cur) {
    focusFirst();
    return true;
  }
  const r = cur.getBoundingClientRect();
  const cx = r.left + r.width / 2;
  const cy = r.top + r.height / 2;
  let best: { el: HTMLElement; score: number } | null = null;
  for (const el of list) {
    if (el === cur) continue;
    const b = el.getBoundingClientRect();
    const x = b.left + b.width / 2;
    const y = b.top + b.height / 2;
    const ahead = dir === "up" ? r.top - y : dir === "down" ? y - r.bottom : dir === "left" ? r.left - x : x - r.right;
    if (ahead < -2) continue;
    const side = dir === "up" || dir === "down" ? Math.abs(x - cx) : Math.abs(y - cy);
    const score = ahead + side * 2.5;
    if (!best || score < best.score) best = { el, score };
  }
  if (best) focus(best.el);
  return !!best;
}

/** Text in an open dialog that is longer than its place (`data-scroll`): its buttons are beside it, not in it. */
function longText(): HTMLElement | null {
  const scopes = document.querySelectorAll<HTMLElement>("[data-nav-scope]");
  const el = scopes.length ? scopes[scopes.length - 1].querySelector<HTMLElement>("[data-scroll]") : null;
  return el && el.scrollHeight > el.clientHeight ? el : null;
}

/** What the right stick scrolls: an open dialog's long text, else the nearest element that scrolls, from the highlighted one up (else the page's main area). */
function scroller(): HTMLElement | null {
  const text = longText();
  if (text) return text;
  let el: HTMLElement | null = current(focusables());
  while (el) {
    const s = getComputedStyle(el);
    if (/(auto|scroll)/.test(s.overflowY) && el.scrollHeight > el.clientHeight) return el;
    el = el.parentElement;
  }
  return document.querySelector<HTMLElement>(".hh-main");
}

/** When a button, a direction or the screen was last pressed. */
let pressed = 0;

/** Nothing lies over the page, and nothing was pressed for `ms`: a question that comes by itself doesn't land under a thumb. */
export function quietFor(ms: number): boolean {
  return isWindowVisible() && !document.querySelector("[data-nav-scope], .hh-notice") && performance.now() - pressed >= ms;
}

type Entry = { current: Handlers; global?: boolean };
/** Sees a button or direction before anything else; `true`: it was meant for it. */
type First = { current: (b: Button | Dir) => boolean };
const Ctx = createContext<{ push: (h: Entry) => () => void; pushFirst: (h: First) => () => void; press: (b: Button) => void } | null>(null);

/**
 * The screen's controller actions (B, X, Y, LB, RB, LT, RT, Start, Select).
 * The most recently mounted handlers win, so a dialog takes over from the
 * page under it. `global` ones (the shell's Start) answer only what the
 * screen on top leaves.
 */
export function useButtons(h: Handlers, global = false) {
  const ctx = useContext(Ctx);
  const ref = useRef<Entry>({ current: h, global });
  ref.current.current = h;
  useEffect(() => ctx?.push(ref.current), [ctx]);
}

/**
 * For what lies over every page and dialog (a message, Notices.tsx): every
 * button and direction goes to `h` first, A too, and no further when it
 * returns `true`.
 */
export function useButtonsFirst(h: First["current"]) {
  const ctx = useContext(Ctx);
  const ref = useRef<First>({ current: h });
  ref.current.current = h;
  useEffect(() => ctx?.pushFirst(ref.current), [ctx]);
}

/**
 * Press a controller button from the screen (touch, the mouse): the bar's
 * Back and menu, the hints. The same as the button itself.
 */
export function usePress(): (b: Button) => void {
  const ctx = useContext(Ctx);
  return (b) => ctx?.press(b);
}

/**
 * Props for a control that touch and the mouse press but the controller
 * doesn't highlight: pressing it leaves the highlight where it was.
 */
export function touchOnly(onPress: () => void) {
  return { type: "button" as const, tabIndex: -1, onMouseDown: (e: React.MouseEvent) => e.preventDefault(), onClick: onPress };
}

/** The standard gamepad's buttons. */
const PAD: Record<number, Button | Dir> = {
  0: "a",
  1: "b",
  2: "x",
  3: "y",
  4: "lb",
  5: "rb",
  6: "lt",
  7: "rt",
  8: "select",
  9: "start",
  12: "up",
  13: "down",
  14: "left",
  15: "right",
};
const KEYS: Record<string, Button | Dir> = {
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
  Enter: "a",
  " ": "a",
  Escape: "b",
  Backspace: "b",
  x: "x",
  y: "y",
  q: "lb",
  e: "rb",
  PageUp: "lb",
  PageDown: "rb",
  Home: "lt",
  End: "rt",
  F1: "start",
  m: "start",
  Tab: "select",
};

// ------------------------------------------------------------------- sounds

const SOUND_KEY = "ludonimbus.hh.sounds";

function readSounds(): boolean {
  try {
    return localStorage.getItem(SOUND_KEY) !== "off";
  } catch {
    return true;
  }
}

let sounds = readSounds();
const soundListeners = new Set<() => void>();

/** Whether the big screen makes its small sounds (a per-device convenience). */
export function useSounds(): [boolean, (on: boolean) => void] {
  const on = useSyncExternalStore(
    (f) => {
      soundListeners.add(f);
      return () => soundListeners.delete(f);
    },
    () => sounds,
  );
  const set = (v: boolean) => {
    sounds = v;
    try {
      localStorage.setItem(SOUND_KEY, v ? "on" : "off");
    } catch {
      /* a private window: for this session only */
    }
    soundListeners.forEach((f) => f());
  };
  return [on, set];
}

let audio: AudioContext | null = null;

/** A short, quiet blip: moving, pressing, going back. */
export function blip(kind: "move" | "press" | "back") {
  if (!sounds) return;
  try {
    audio ??= new AudioContext();
    const t = audio.currentTime;
    const osc = audio.createOscillator();
    const gain = audio.createGain();
    osc.type = "sine";
    osc.frequency.value = kind === "move" ? 1320 : kind === "press" ? 880 : 520;
    gain.gain.setValueAtTime(0.0001, t);
    gain.gain.exponentialRampToValueAtTime(0.035, t + 0.006);
    gain.gain.exponentialRampToValueAtTime(0.0001, t + (kind === "move" ? 0.035 : 0.07));
    osc.connect(gain).connect(audio.destination);
    osc.start(t);
    osc.stop(t + 0.08);
  } catch {
    /* no audio: silent */
  }
}

/** Installs the keyboard and controller listeners for everything inside. */
export function NavRoot({ children }: { children: ReactNode }) {
  const stack = useRef<Entry[]>([]);
  const first = useRef<First[]>([]);
  const fireRef = useRef<(b: Button | Dir) => void>(() => undefined);
  const value = useRef({
    push: (h: Entry) => {
      stack.current.push(h);
      return () => {
        stack.current = stack.current.filter((x) => x !== h);
      };
    },
    pushFirst: (h: First) => {
      first.current.push(h);
      return () => {
        first.current = first.current.filter((x) => x !== h);
      };
    },
    press: (b: Button) => fireRef.current(b),
  });

  // Linux: the controllers the app reads itself (pads.rs), each by its number: what it holds, its right
  // stick; what was pressed since the last frame, so a press let go before it still counts once; and
  // what was held while the window didn't have the focus (a game in front) or when the loop started
  // again, which counts once let go and pressed again.
  const native = useRef({
    held: new Map<number, Set<Button | Dir>>(),
    scroll: new Map<number, number>(),
    tapped: new Set<Button | Dir>(),
    stale: new Set<Button | Dir>(),
  });
  useTauriEvent<Pad>("pad", (p) => {
    const n = native.current;
    if ("scroll" in p) {
      n.scroll.set(p.dev, p.scroll);
      return;
    }
    let held = n.held.get(p.dev);
    if (!held) n.held.set(p.dev, (held = new Set()));
    if (p.down) {
      held.add(p.b);
      n.tapped.add(p.b);
      setLayout(p.kind);
    } else {
      held.delete(p.b);
      if (![...n.held.values()].some((s) => s.has(p.b))) n.stale.delete(p.b);
    }
  });
  useEffect(() => {
    api.padsStart().catch(() => undefined);
  }, []);

  useEffect(() => {
    const fire = (b: Button | Dir) => {
      pressed = performance.now();
      if (first.current[first.current.length - 1]?.current(b)) return;
      if (b === "up" || b === "down" || b === "left" || b === "right") {
        if (move(b)) blip("move");
        else if (b === "up" || b === "down") longText()?.scrollBy({ top: b === "up" ? -90 : 90, behavior: "smooth" });
        return;
      }
      if (b === "a") {
        const el = current(focusables());
        blip("press");
        if (el) el.click();
        else focusFirst();
        return;
      }
      // The topmost screen or dialog answers; the shell's global handlers (Start: the menu) only when it doesn't.
      const local = stack.current.filter((x) => !x.global);
      const top = local[local.length - 1];
      const h = top?.current[b] ?? (b === "start" ? [...stack.current].reverse().find((x) => x.global && x.current.start)?.current.start : undefined);
      if (h) {
        blip(b === "b" ? "back" : "press");
        h();
      }
    };
    fireRef.current = fire;

    const onKey = (e: KeyboardEvent) => {
      // Typing in a field: only Escape leaves it.
      const typing = (e.target as HTMLElement)?.tagName === "INPUT" && e.key !== "Escape";
      const b = KEYS[e.key];
      if (!b || typing || e.altKey || e.ctrlKey || e.metaKey) return;
      e.preventDefault();
      fire(b);
    };
    window.addEventListener("keydown", onKey);
    // Touch and mouse move the highlight too.
    const onFocus = (e: FocusEvent) => mark(e.target as Element);
    document.addEventListener("focusin", onFocus);
    const onPointer = () => (pressed = performance.now());
    window.addEventListener("pointerdown", onPointer, true);

    // Gamepad: edge-triggered buttons, held directions repeat, the right
    // stick scrolls; paused while the window is hidden.
    let raf = 0;
    const held: Record<string, number> = {};
    let fresh = true;
    const loop = (t: number) => {
      raf = 0;
      if (!isWindowVisible()) return;
      const pads = navigator.getGamepads ? navigator.getGamepads() : [];
      const down = new Set<Button | Dir>();
      let scroll = 0;
      for (const p of pads) {
        if (!p) continue;
        if (p.buttons.some((btn) => btn.pressed)) setLayout(layoutOf(p.id));
        p.buttons.forEach((btn, i) => btn.pressed && PAD[i] && down.add(PAD[i]));
        const [ax = 0, ay = 0, , ry = 0] = p.axes;
        if (ax < -0.6) down.add("left");
        if (ax > 0.6) down.add("right");
        if (ay < -0.6) down.add("up");
        if (ay > 0.6) down.add("down");
        if (Math.abs(ry) > 0.2) scroll += ry;
      }
      // Added to the browser's: one press either way is one press. Only while this window has the
      // focus, which the browser's own gamepads need too: a game started from here has it then.
      // Taps while the loop wasn't running (the window hidden) or without the focus don't count.
      const n = native.current;
      const nat = new Set<Button | Dir>();
      for (const s of n.held.values()) for (const b of s) nat.add(b);
      const focused = document.hasFocus();
      if (!focused || fresh) {
        for (const b of nat) n.stale.add(b);
        n.tapped.clear();
      }
      fresh = false;
      for (const b of n.tapped) nat.add(b);
      n.tapped.clear();
      for (const b of nat) if (!n.stale.has(b)) down.add(b);
      if (focused) for (const v of n.scroll.values()) scroll += v;
      if (scroll) scroller()?.scrollBy({ top: scroll * 22 });
      for (const b of down) {
        const since = held[b];
        const dir = b === "up" || b === "down" || b === "left" || b === "right";
        if (since === undefined) {
          held[b] = t;
          fire(b);
        } else if (dir && t - since > 380) {
          held[b] = t - 380 + 110;
          fire(b);
        }
      }
      for (const b of Object.keys(held)) if (!down.has(b as Button | Dir)) delete held[b];
      raf = requestAnimationFrame(loop);
    };
    const startLoop = () => {
      if (!raf && isWindowVisible()) {
        fresh = true;
        raf = requestAnimationFrame(loop);
      }
    };
    const stopLoop = () => {
      if (raf) {
        cancelAnimationFrame(raf);
        raf = 0;
      }
      for (const b of Object.keys(held)) delete held[b];
    };
    startLoop();
    const unsubVis = subscribeWindowVisible((v) => (v ? startLoop() : stopLoop()));
    return () => {
      window.removeEventListener("keydown", onKey);
      document.removeEventListener("focusin", onFocus);
      window.removeEventListener("pointerdown", onPointer, true);
      unsubVis();
      stopLoop();
    };
  }, []);

  return <Ctx.Provider value={value.current}>{children}</Ctx.Provider>;
}

/**
 * Whose button names to show: by the controller last used (Xbox, also the
 * built-in controls of Windows handhelds; PlayStation; Nintendo; Steam Deck
 * and Steam Controller), unless the user chose one. The buttons are the same
 * places either way ("a" is the bottom one), only their names differ.
 */
export type Layout = "xbox" | "playstation" | "nintendo" | "deck";
const LAYOUT_KEY = "ludonimbus.hh.layout";

function readChosen(): Layout | null {
  try {
    const v = localStorage.getItem(LAYOUT_KEY);
    return v === "xbox" || v === "playstation" || v === "nintendo" || v === "deck" ? v : null;
  } catch {
    return null;
  }
}

let chosen: Layout | null = readChosen();
let seen: Layout = "xbox";
const layoutListeners = new Set<() => void>();

/** The Gamepad API's id: "… (STANDARD GAMEPAD Vendor: 054c Product: 0ce6)" on Windows, "054c-0ce6-…" on Linux. */
export function layoutOf(id: string): Layout {
  const s = id.toLowerCase();
  if (/vendor: 054c|^054c-|dualsense|dualshock|playstation/.test(s)) return "playstation";
  if (/vendor: 057e|^057e-|pro controller|joy-con/.test(s)) return "nintendo";
  if (/vendor: 28de|^28de-|steam deck|steam controller|valve/.test(s)) return "deck";
  return "xbox";
}

function notify() {
  layoutListeners.forEach((f) => f());
}

function setLayout(l: Layout) {
  if (l === seen) return;
  seen = l;
  if (!chosen) notify();
}

/** The layout shown, and the one chosen ("auto": by the controller). */
export function useLayout(): Layout {
  return useSyncExternalStore(
    (f) => {
      layoutListeners.add(f);
      return () => layoutListeners.delete(f);
    },
    () => chosen ?? seen,
  );
}

export function chosenLayout(): Layout | null {
  return chosen;
}

/** Choose whose button names to show (`null`: by the controller). */
export function chooseLayout(l: Layout | null) {
  chosen = l;
  try {
    if (l) localStorage.setItem(LAYOUT_KEY, l);
    else localStorage.removeItem(LAYOUT_KEY);
  } catch {
    /* for this session only */
  }
  notify();
}

/** The buttons' names on each controller: what a screen reader says for a glyph. */
const GLYPHS: Record<Layout, Record<Button, string>> = {
  xbox: { a: "A", b: "B", x: "X", y: "Y", lb: "LB", rb: "RB", lt: "LT", rt: "RT", start: "Menu", select: "View" },
  playstation: { a: "Cross", b: "Circle", x: "Square", y: "Triangle", lb: "L1", rb: "R1", lt: "L2", rt: "R2", start: "Options", select: "Create" },
  nintendo: { a: "B", b: "A", x: "Y", y: "X", lb: "L", rb: "R", lt: "ZL", rt: "ZR", start: "+", select: "−" },
  deck: { a: "A", b: "B", x: "X", y: "Y", lb: "L1", rb: "R1", lt: "L2", rt: "R2", start: "Menu", select: "View" },
};

/**
 * A controller button's glyph, drawn as on the controller in use (Kenney's
 * Input Prompts, CC0: glyphs.ts). One square box for every button, so text
 * beside it lines up the same whichever controller it is.
 */
export function Glyph({ b }: { b: Button }) {
  const l = useLayout();
  return (
    <svg className={`hh-glyph hh-glyph-${b}`} viewBox="6 6 52 52" role="img" aria-label={GLYPHS[l][b]}>
      {GLYPH_ART[l][b].map((p, i) => (
        <path key={i} d={p.d} fill={p.fill ?? "currentColor"} />
      ))}
    </svg>
  );
}

/** The bottom bar: what each button does on this screen; touch or click one to press it. */
export function Hints({ items }: { items: Array<[Button, string]> }) {
  const press = usePress();
  return (
    <div className="hh-hints">
      {items.map(([b, label]) => (
        <button key={b + label} className="hh-hint" {...touchOnly(() => press(b))}>
          <Glyph b={b} /> {label}
        </button>
      ))}
    </div>
  );
}
