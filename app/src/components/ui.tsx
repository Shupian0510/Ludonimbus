// The interface's basic parts and its overlays (docs/ui-design.md §3):
// Toast (results, undo), Tooltip (names on hover; Hint is its "?"),
// Popconfirm (a small anchored question), Modal (blocking decisions and
// flows), Alert (an inline line in a state colour), Drawer (secondary detail
// beside the page). Everything that floats shares one stack, so Escape and
// clicks outside reach only the top layer.
import {
  cloneElement,
  createContext,
  isValidElement,
  ReactElement,
  ReactNode,
  RefObject,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { msg, useT } from "../i18n";

// ---------------------------------------------------------------------------
// Icons (inline, 1.6px strokes)

const paths: Record<string, ReactNode> = {
  grid: <path d="M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z" />,
  list: <path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01" />,
  plus: <path d="M12 5v14M5 12h14" />,
  sync: <path d="M20 11a8 8 0 0 0-14.3-4.9L4 8m0-4v4h4M4 13a8 8 0 0 0 14.3 4.9L20 16m0 4v-4h-4" />,
  cloud: <path d="M7 18a5 5 0 0 1-.9-9.9A6 6 0 0 1 17.7 9 4.5 4.5 0 0 1 17.5 18z" />,
  /** Kept nowhere by Ludonimbus (a Steam game set to 「不备份」). */
  "cloud-off": <path d="M9.6 6.4A6 6 0 0 1 17.7 9a4.5 4.5 0 0 1 2.6 7.6M16.5 18H7a5 5 0 0 1-1.6-9.7M3.5 3.5l17 17" />,
  upload: <path d="M12 16V4m0 0-4 4m4-4 4 4M4 16v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />,
  download: <path d="M12 4v12m0 0-4-4m4 4 4-4M4 16v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />,
  folder: <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />,
  settings: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />
    </>
  ),
  devices: <path d="M4 5h16v10H4zM2 19h20M9 15v4M15 15v4" />,
  library: <path d="M4 4h4v16H4zM10 4h4v16h-4zM16 5l4 1-3 14-4-1z" />,
  back: <path d="M15 18l-6-6 6-6" />,
  lock: (
    <>
      <rect x="5" y="11" width="14" height="10" rx="2" />
      <path d="M8 11V7a4 4 0 0 1 8 0v4" />
    </>
  ),
  unlock: (
    <>
      <rect x="5" y="11" width="14" height="10" rx="2" />
      <path d="M8 11V7a4 4 0 0 1 7.5-2" />
    </>
  ),
  trash: <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" />,
  restore: <path d="M3 12a9 9 0 1 0 3-6.7L3 8m0-5v5h5M12 7v5l3 3" />,
  edit: <path d="M4 20h4L19 9l-4-4L4 16zM14 6l4 4" />,
  steam: (
    <>
      <circle cx="12" cy="12" r="9" />
      <circle cx="15" cy="9" r="2.5" />
      <path d="M3.5 14.5l5 2a3 3 0 0 0 5-2.3l1.5-3" />
    </>
  ),
  warn: <path d="M12 3l9.5 17h-19zM12 10v4M12 17h.01" />,
  /** Something to know (Alert info). */
  info: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11v5.5M12 7.6h.01" />
    </>
  ),
  /** Something went wrong (Alert bad). */
  alert: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7.5v5.5M12 16.4h.01" />
    </>
  ),
  check: <path d="M5 12l5 5L20 7" />,
  x: <path d="M6 6l12 12M18 6L6 18" />,
  search: (
    <>
      <circle cx="11" cy="11" r="7" />
      <path d="M20 20l-4-4" />
    </>
  ),
  play: <path d="M7 4l13 8-13 8z" />,
  star: <path d="M12 3.5l2.6 5.4 5.9.8-4.3 4.1 1 5.9L12 16.9l-5.2 2.8 1-5.9-4.3-4.1 5.9-.8z" />,
  locate: (
    <>
      <circle cx="12" cy="12" r="7" />
      <path d="M12 2v3M12 19v3M2 12h3M19 12h3" />
    </>
  ),
  clock: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 2" />
    </>
  ),
  sliders: (
    <>
      <path d="M4 7h9M17 7h3M4 17h3M11 17h9" />
      <circle cx="15" cy="7" r="2" />
      <circle cx="9" cy="17" r="2" />
    </>
  ),
  image: (
    <>
      <rect x="3.5" y="5" width="17" height="14" rx="2" />
      <circle cx="9" cy="10" r="1.6" />
      <path d="m20.5 16-5-5-8 8" />
    </>
  ),
  /** Saves from one version of a game to another. */
  transfer: <path d="M4 8h13m0 0-3.5-3.5M17 8l-3.5 3.5M20 16H7m0 0 3.5-3.5M7 16l3.5 3.5" />,
  link: <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />,
  more: <path d="M5.5 12h.01M12 12h.01M18.5 12h.01" strokeWidth={2.6} />,
  chevron: <path d="M9 6l6 6-6 6" />,
  down: <path d="M6 9l6 6 6-6" />,
  /** From one save to another (comparisons). */
  arrow: <path d="M4 12h15m0 0-5-5m5 5-5 5" />,
  "arrow-up": <path d="M12 19V6m0 0-5 5m5-5 5 5" />,
  "arrow-down": <path d="M12 5v13m0 0-5-5m5 5 5-5" />,
  file: <path d="M6 3h8l4 4v14H6zM14 3v4h4" />,
  /** Kept first, can be undone. */
  shield: <path d="M12 3l7 3v5c0 4.5-3 8.2-7 10-4-1.8-7-5.5-7-10V6zM9 12l2 2 4-4" />,
  // Kinds of device (generic shapes; programs are shown by their own icons).
  "dev-desktop": <path d="M3.5 5h17v11h-17zM8.5 20h7M12 16v4" />,
  "dev-laptop": <path d="M5 6h14v9H5zM2.5 18.5h19" />,
  "dev-handheld": (
    <>
      <rect x="2" y="7" width="20" height="10" rx="4" />
      <path d="M8 9.5h8v5H8zM4.6 11.2v1.6M3.8 12h1.6" />
      <circle cx="19" cy="12" r=".9" />
    </>
  ),
  "dev-deck": (
    <>
      <rect x="1.5" y="7.5" width="21" height="9" rx="3.5" />
      <path d="M7.5 9.5h9v5h-9z" />
      <circle cx="4.5" cy="10.5" r=".9" />
      <circle cx="19.5" cy="10.5" r=".9" />
      <path d="M3.8 13.6h1.4M18.8 13.6h1.4" />
    </>
  ),
  "dev-switch": (
    <>
      <path d="M8 6h8v12H8z" />
      <path d="M8 6H6a3 3 0 0 0-3 3v6a3 3 0 0 0 3 3h2M16 6h2a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3h-2" />
      <circle cx="5.5" cy="10" r=".8" />
      <circle cx="18.5" cy="14" r=".8" />
    </>
  ),
};

export function Icon({ name, size = 18 }: { name: keyof typeof paths | string; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      {paths[name]}
    </svg>
  );
}

// ---------------------------------------------------------------------------
// Motion and layers

/** The system asks for less motion: overlays appear and leave at once. */
export function reducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** How long a leaving overlay stays on screen (--dur-2 in styles.css). */
const LEAVE_MS = 170;

/**
 * Lets an overlay leave with motion although its owner unmounts it: a copy
 * of its last frame takes its place for a moment and fades out (the
 * `leaving` class). The copy does nothing and is never read.
 */
function useLeaveGhost(ref: RefObject<HTMLElement>) {
  useLayoutEffect(() => {
    const node = ref.current;
    return () => {
      if (!node || reducedMotion()) return;
      const parent = node.parentNode;
      const next = node.nextSibling;
      const ghost = node.cloneNode(true) as HTMLElement;
      // React removes the node right after this; StrictMode's second run doesn't.
      queueMicrotask(() => {
        if (node.isConnected) return;
        ghost.classList.add("leaving");
        ghost.setAttribute("aria-hidden", "true");
        ghost.setAttribute("inert", "");
        ghost.style.pointerEvents = "none";
        if (parent && parent.isConnected) parent.insertBefore(ghost, next && next.parentNode === parent ? next : null);
        else document.body.appendChild(ghost);
        setTimeout(() => ghost.remove(), LEAVE_MS + 30);
      });
    };
  }, [ref]);
}

if (typeof document !== "undefined") {
  // Artwork fades in once it has loaded (overlays.css): images say so here.
  // A failed one counts too, so it shows as it did before.
  const loaded = (e: Event) => {
    if (e.target instanceof HTMLImageElement) e.target.setAttribute("data-loaded", "");
  };
  document.addEventListener("load", loaded, true);
  document.addEventListener("error", loaded, true);
}

/** One floating layer: menus, popconfirms, modals, drawers. */
interface Layer {
  id: number;
  /** What Escape does to it; null: nothing (it is busy or locked), and nothing under it either. */
  escape: { current: (() => void) | null };
}
const layers: Layer[] = [];
let layerSeq = 0;
/** Hides the tooltip on screen; true when there was one. */
let hideTooltip: () => boolean = () => false;

if (typeof window !== "undefined") {
  // Escape reaches the tooltip first, then the top layer only.
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (hideTooltip()) {
        e.stopImmediatePropagation();
        return;
      }
      const top = layers[layers.length - 1];
      if (!top) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      top.escape.current?.();
    },
    true,
  );
}

/**
 * Puts a floating thing on the layer stack while `open`. Escape goes to the
 * top layer only; the returned function says whether this one is on top
 * (clicks outside close only the top layer).
 */
export function useLayer(open: boolean, onEscape: (() => void) | null): () => boolean {
  const id = useRef(0);
  const escape = useRef(onEscape);
  escape.current = onEscape;
  useLayoutEffect(() => {
    if (!open) return;
    const layer: Layer = { id: ++layerSeq, escape };
    id.current = layer.id;
    layers.push(layer);
    return () => {
      const i = layers.indexOf(layer);
      if (i >= 0) layers.splice(i, 1);
    };
  }, [open]);
  return useCallback(() => layers.length > 0 && layers[layers.length - 1].id === id.current, []);
}

/** Where a floating box goes next to what it belongs to, kept inside the window. */
function place(anchor: DOMRect, box: { width: number; height: number }, prefer: "top" | "bottom", align: "center" | "start" | "end", gap = 8) {
  const m = 8;
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const above = anchor.top - gap - box.height >= m;
  const below = anchor.bottom + gap + box.height <= vh - m;
  const side = prefer === "top" ? (above || anchor.top > vh - anchor.bottom ? "top" : "bottom") : below || vh - anchor.bottom >= anchor.top ? "bottom" : "top";
  const rawLeft = align === "center" ? anchor.left + anchor.width / 2 - box.width / 2 : align === "start" ? anchor.left : anchor.right - box.width;
  const left = Math.round(Math.max(m, Math.min(rawLeft, vw - m - box.width)));
  const rawTop = side === "top" ? anchor.top - gap - box.height : anchor.bottom + gap;
  const top = Math.round(Math.max(m, Math.min(rawTop, vh - m - box.height)));
  // The arrow points at the anchor's middle.
  const arrow = Math.round(Math.max(12, Math.min(anchor.left + anchor.width / 2 - left, box.width - 12)));
  return { top, left, side, arrow };
}

/**
 * A box floating against the window (in <body>, so nothing around the
 * anchor clips or moves it), placed next to `anchor` once measured.
 */
function Floating({
  anchor,
  prefer = "bottom",
  align = "center",
  gap,
  className,
  children,
  boxRef,
  ...rest
}: {
  anchor: Element;
  prefer?: "top" | "bottom";
  align?: "center" | "start" | "end";
  gap?: number;
  className: string;
  children: ReactNode;
  boxRef?: RefObject<HTMLDivElement>;
} & Omit<React.HTMLAttributes<HTMLDivElement>, "className" | "children">) {
  const own = useRef<HTMLDivElement>(null);
  const ref = boxRef ?? own;
  const [at, setAt] = useState<ReturnType<typeof place> | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const next = place(anchor.getBoundingClientRect(), { width: el.offsetWidth, height: el.offsetHeight }, prefer, align, gap);
    setAt((a) => (a && a.top === next.top && a.left === next.left && a.side === next.side && a.arrow === next.arrow ? a : next));
  }, [anchor, prefer, align, gap, ref, children]);
  useLeaveGhost(ref);
  return createPortal(
    <div
      ref={ref}
      className={`${className} floating`}
      data-side={at?.side ?? prefer}
      style={{ top: at?.top ?? 0, left: at?.left ?? 0, visibility: at ? undefined : "hidden", ["--arrow" as string]: `${at?.arrow ?? 0}px` }}
      {...rest}
    >
      {children}
    </div>,
    document.body,
  );
}

/** What has the keyboard focus now (the button just pressed), to anchor a Popconfirm to. */
export function focusAnchor(): HTMLElement | null {
  const el = document.activeElement;
  return el instanceof HTMLElement && el !== document.body && el.getClientRects().length > 0 ? el : null;
}

// ---------------------------------------------------------------------------
// Basic controls

type BtnProps = {
  children?: ReactNode;
  onClick?: () => void | Promise<unknown>;
  kind?: "primary" | "secondary" | "ghost" | "danger";
  icon?: string;
  disabled?: boolean;
  small?: boolean;
  title?: string;
  busyText?: string;
};

/**
 * Inside a Modal or Drawer: whether a button is in its footer, and the
 * dialog's busy count. A footer button that is working holds the dialog
 * (no Escape, no ✕, no click outside) and the other footer buttons wait.
 */
const DialogCtx = createContext<{ footer: boolean; busy: boolean; hold: (n: number) => void } | null>(null);

/** Button that shows a spinner while its async handler runs. */
export function Button({ children, onClick, kind = "secondary", icon, disabled, small, title, busyText }: BtnProps) {
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  const dialog = useContext(DialogCtx);
  const holding = !!dialog?.footer && busy;
  const hold = dialog?.hold;
  // Set again on mount: StrictMode (dev) unmounts and remounts once.
  useEffect(() => {
    mounted.current = true;
    return () => void (mounted.current = false);
  }, []);
  useEffect(() => {
    if (!holding || !hold) return;
    hold(1);
    return () => hold(-1);
  }, [holding, hold]);
  const click = async () => {
    if (!onClick || busy) return;
    const r = onClick();
    if (r instanceof Promise) {
      setBusy(true);
      try {
        await r;
      } finally {
        if (mounted.current) setBusy(false);
      }
    }
  };
  const waiting = !!dialog?.footer && dialog.busy && !busy;
  return (
    <button
      className={`btn btn-${kind}${small ? " btn-sm" : ""}${busy ? " busy" : ""}`}
      onClick={click}
      disabled={disabled || busy || waiting}
      title={title}
      aria-busy={busy || undefined}
    >
      {busy && <span className="spinner" />}
      {icon && <Icon name={icon} size={small ? 15 : 17} />}
      {busy && busyText ? busyText : children}
    </button>
  );
}

export function Toggle({ checked, onChange, disabled }: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <button
      className={`toggle${checked ? " on" : ""}`}
      onClick={() => !disabled && onChange(!checked)}
      disabled={disabled}
      role="switch"
      aria-checked={checked}
    >
      <span />
    </button>
  );
}

export function Badge({ tone, children }: { tone: "ok" | "info" | "warn" | "bad" | "muted"; children: ReactNode }) {
  return <span className={`badge badge-${tone}`}>{children}</span>;
}

export function Spinner() {
  return <span className="spinner" />;
}

/** How far something has got (0–1): the fill glides to each new value. Unknown: a sliver. */
export function ProgressBar({ value, title }: { value: number | null | undefined; title?: string }) {
  const share = value == null || !Number.isFinite(value) ? 0.04 : Math.max(0.02, Math.min(1, value));
  return (
    <span className="progress-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={value == null ? undefined : Math.round(share * 100)} title={title}>
      <i style={{ transform: `scaleX(${share})` }} />
    </span>
  );
}

/**
 * Placeholders in the shape of what is loading: rows of a list, cards of a
 * grid, lines of text, the library's covers and its overview's figures.
 * They shimmer a few times, then hold still.
 */
export function Skeleton({ kind = "row", count = 3 }: { kind?: "row" | "card" | "line" | "cover" | "tile"; count?: number }) {
  return (
    <div className={`skeleton skeleton-${kind}s`} aria-busy="true">
      {Array.from({ length: count }, (_, i) => (
        <span key={i} className={`skeleton-${kind}`} style={{ ["--i" as string]: i }} />
      ))}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Tooltip and Hint

/**
 * A name or a short note on hover and keyboard focus. Any element with a
 * `title` (or `data-tip`) gets it from the tooltip layer, so writing
 * `title=` is enough; this wrapper is for placing it below instead of above.
 */
export function Tooltip({ text, side, children }: { text: string | null | undefined; side?: "top" | "bottom"; children: ReactElement }) {
  if (!text || !isValidElement(children)) return children;
  return cloneElement(children as ReactElement<Record<string, unknown>>, { "data-tip": text, "data-tip-side": side });
}

/**
 * A "?" next to a title: what the thing is for, shown on hover or focus
 * (the tooltip layer's look). Its size is fixed: no row, banner or grid
 * around it can stretch or squash it.
 */
export function Hint({ text }: { text: string }) {
  return (
    <span
      className="hint"
      data-tip={text}
      data-tip-kind="hint"
      aria-label={text}
      tabIndex={0}
      role="note"
      // Inside a <label>, a click is not one on the field.
      onClick={(e) => e.preventDefault()}
    >
      ?
    </span>
  );
}

const TIP_SELECTOR = "[data-tip], [title]";

/**
 * The one tooltip on screen, for whatever the pointer rests on or the
 * keyboard reaches: names of icon buttons, full texts of cut-short ones,
 * the "?" of a Hint. Native `title` tooltips are taken over (the attribute
 * is put aside while the tooltip shows, and put back after).
 */
function TooltipLayer() {
  const [tip, setTip] = useState<{ el: Element; text: string; hint: boolean; side: "top" | "bottom" } | null>(null);
  const current = useRef<Element | null>(null);
  const shown = useRef(false);
  const timer = useRef(0);
  const warmUntil = useRef(0);

  useEffect(() => {
    const restore = (el: Element) => {
      const kept = el.getAttribute("data-ln-title");
      if (kept === null) return;
      el.removeAttribute("data-ln-title");
      if (!el.hasAttribute("title")) el.setAttribute("title", kept);
    };
    // True when a tooltip was on screen (only then does Escape stop at it).
    const hide = () => {
      window.clearTimeout(timer.current);
      const el = current.current;
      const was = shown.current;
      current.current = null;
      shown.current = false;
      if (!el) return false;
      restore(el);
      if (was) warmUntil.current = Date.now() + 400;
      setTip(null);
      return was;
    };
    hideTooltip = hide;
    const textOf = (el: Element) => {
      const tip = el.getAttribute("data-tip");
      if (tip) return tip;
      const title = el.getAttribute("title");
      if (title) {
        // Put aside, so the system's own tooltip doesn't show as well.
        el.setAttribute("data-ln-title", title);
        el.removeAttribute("title");
        return title;
      }
      return el.getAttribute("data-ln-title");
    };
    const show = (el: Element, immediate: boolean) => {
      if (el === current.current) return;
      if (current.current) hide();
      const text = textOf(el);
      if (!text) return;
      current.current = el;
      const hint = el.getAttribute("data-tip-kind") === "hint";
      const side = (el.getAttribute("data-tip-side") as "top" | "bottom" | null) ?? (hint ? "bottom" : "top");
      const delay = immediate || hint || Date.now() < warmUntil.current ? (hint ? 60 : 0) : 450;
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => {
        if (current.current !== el || !el.isConnected) return;
        shown.current = true;
        setTip({ el, text, hint, side });
      }, delay);
    };
    const over = (e: PointerEvent) => {
      if (e.pointerType === "touch") return;
      const el = (e.target as Element | null)?.closest?.(TIP_SELECTOR);
      if (el && !el.closest(".tip")) show(el, false);
      else if (current.current) hide();
    };
    const out = (e: PointerEvent) => {
      const el = current.current;
      if (el && !(e.relatedTarget instanceof Node && el.contains(e.relatedTarget))) hide();
    };
    const focusIn = (e: FocusEvent) => {
      const target = e.target as Element | null;
      const el = target?.closest?.(TIP_SELECTOR);
      if (!el) return;
      // The "?" shows its text on any focus; names only for the keyboard, and not on the handheld screen.
      const isHint = el.getAttribute("data-tip-kind") === "hint";
      if (isHint || (target?.matches(":focus-visible") && !el.closest(".hh"))) show(el, true);
    };
    const focusOut = (e: FocusEvent) => {
      if (current.current && e.target instanceof Node && current.current.contains(e.target)) hide();
    };
    const away = () => void hide();
    document.addEventListener("pointerover", over);
    document.addEventListener("pointerout", out);
    document.addEventListener("focusin", focusIn);
    document.addEventListener("focusout", focusOut);
    document.addEventListener("pointerdown", away, true);
    document.addEventListener("wheel", away, { capture: true, passive: true });
    window.addEventListener("scroll", away, true);
    window.addEventListener("blur", away);
    return () => {
      hide();
      hideTooltip = () => false;
      document.removeEventListener("pointerover", over);
      document.removeEventListener("pointerout", out);
      document.removeEventListener("focusin", focusIn);
      document.removeEventListener("focusout", focusOut);
      document.removeEventListener("pointerdown", away, true);
      document.removeEventListener("wheel", away, true);
      window.removeEventListener("scroll", away, true);
      window.removeEventListener("blur", away);
    };
  }, []);

  if (!tip || !tip.el.isConnected) return null;
  return (
    <Floating
      anchor={tip.el}
      prefer={tip.side}
      align={tip.hint ? "start" : "center"}
      gap={tip.hint ? 8 : 7}
      className={`tip${tip.hint ? " tip-hint" : ""}`}
      role="tooltip"
    >
      {tip.text}
    </Floating>
  );
}

// ---------------------------------------------------------------------------
// Menu and Popconfirm

export interface MenuItem {
  label: string;
  icon?: string;
  onClick: () => void | Promise<unknown>;
  disabled?: boolean;
  /** Why it is disabled, or what it does. */
  title?: string;
  danger?: boolean;
  /** One of several choices: the one in effect has a check mark. */
  checked?: boolean;
  /** A line above this item. */
  divider?: boolean;
  /** What it does, behind a "?" after the label. */
  hint?: string;
}

/**
 * A button that opens a short list of actions under it. The list floats
 * against the window, so a row that clips its content doesn't cut it off.
 */
export function Menu({
  items,
  title,
  children,
  className = "icon-btn",
  disabled,
}: {
  items: MenuItem[];
  /** The button's name (shown on hover; read by screen readers). */
  title: string;
  /** The button's content; three dots when left out. */
  children?: ReactNode;
  className?: string;
  disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const btn = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const close = useCallback((refocus: boolean) => {
    setOpen(false);
    if (refocus) btn.current?.focus({ preventScroll: true });
  }, []);
  const isTop = useLayer(open, () => close(true));
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => {
      if (isTop() && !list.current?.contains(e.target as Node) && !btn.current?.contains(e.target as Node)) close(false);
    };
    const away = () => close(false);
    document.addEventListener("mousedown", down);
    window.addEventListener("resize", away);
    window.addEventListener("scroll", away, true);
    const first = window.requestAnimationFrame(() => list.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus({ preventScroll: true }));
    return () => {
      window.cancelAnimationFrame(first);
      document.removeEventListener("mousedown", down);
      window.removeEventListener("resize", away);
      window.removeEventListener("scroll", away, true);
    };
  }, [open, isTop, close]);
  const arrows = (e: React.KeyboardEvent) => {
    if (e.key === "Tab") return close(false);
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp" && e.key !== "Home" && e.key !== "End") return;
    e.preventDefault();
    const all = [...(list.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const i = all.indexOf(document.activeElement as HTMLButtonElement);
    const next = e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : (i + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length;
    all[next]?.focus();
  };
  return (
    <>
      <button
        ref={btn}
        className={`${className}${open ? " open" : ""}`}
        title={title}
        aria-label={title}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        disabled={disabled}
      >
        {children ?? <Icon name="more" size={16} />}
      </button>
      {open && btn.current && (
        <Floating anchor={btn.current} boxRef={list} prefer="bottom" align="end" gap={6} className="menu" role="menu" onKeyDown={arrows}>
          {items.map((it) => (
            <button
              key={it.label}
              role="menuitem"
              className={`menu-item${it.danger ? " danger" : ""}${it.divider ? " divider" : ""}`}
              disabled={it.disabled}
              title={it.title}
              onClick={() => {
                // Back on the button first: a Popconfirm the action asks points at it.
                close(true);
                void it.onClick();
              }}
            >
              <span className="menu-mark">{it.checked ? <Icon name="check" size={14} /> : it.icon ? <Icon name={it.icon} size={15} /> : null}</span>
              <span className="menu-label">{it.label}</span>
              {it.hint && <Hint text={it.hint} />}
            </button>
          ))}
        </Floating>
      )}
    </>
  );
}

interface PopconfirmText {
  title: string;
  /** One more line under the title, when the title alone doesn't say enough. */
  text?: ReactNode;
  /** The confirm button; 确定 when left out. */
  confirm?: string;
  danger?: boolean;
}

/** The small question itself, floating at `anchor`. */
function PopconfirmBox({ anchor, title, text, confirm, danger, onDone }: PopconfirmText & { anchor: Element; onDone: (ok: boolean) => void }) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  const id = useId();
  const done = useRef(onDone);
  done.current = onDone;
  const isTop = useLayer(true, () => done.current(false));
  // The control that asks looks pressed, not busy, while it asks.
  useEffect(() => {
    anchor.setAttribute("data-asking", "");
    return () => anchor.removeAttribute("data-asking");
  }, [anchor]);
  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (isTop() && !box.current?.contains(e.target as Node)) done.current(false);
    };
    document.addEventListener("mousedown", down);
    // A dangerous answer starts on 取消; Enter on the focused button answers.
    const first = window.requestAnimationFrame(() => box.current?.querySelector<HTMLButtonElement>(danger ? ".btn-ghost" : ".btn-primary")?.focus({ preventScroll: true }));
    return () => {
      document.removeEventListener("mousedown", down);
      window.cancelAnimationFrame(first);
      // Answered: the keyboard goes back to the control that asked (a frame
      // later: a Button that asked is still busy, so disabled, right now).
      window.requestAnimationFrame(() => {
        const active = document.activeElement;
        if ((!active || active === document.body) && anchor instanceof HTMLElement && anchor.isConnected) anchor.focus({ preventScroll: true });
      });
    };
  }, [isTop, danger, anchor]);
  return (
    <DialogCtx.Provider value={null}>
      <Floating anchor={anchor} boxRef={box} prefer="bottom" align="center" className={`popconfirm${danger ? " danger" : ""}`} role="alertdialog" aria-labelledby={id}>
        <div className="popconfirm-head">
          <Icon name={danger ? "warn" : "info"} size={16} />
          <b id={id}>{title}</b>
        </div>
        {text && <div className="popconfirm-text">{text}</div>}
        <div className="popconfirm-foot">
          <Button small kind="ghost" onClick={() => onDone(false)}>
            {t.common.cancel}
          </Button>
          <Button small kind={danger ? "danger" : "primary"} onClick={() => onDone(true)}>
            {confirm ?? t.common.ok}
          </Button>
        </div>
      </Floating>
    </DialogCtx.Provider>
  );
}

/**
 * A small question at the control that asks it, for actions that are easy
 * to undo or to redo but would surprise (remove a game from the library,
 * give a game back to Steam Cloud). Overwriting saves and deleting ask in a
 * Modal instead. Wraps one control: its click asks, 「确定」 runs `onConfirm`.
 * From code: `ui.confirm({ …, anchor })`.
 */
export function Popconfirm({ children, onConfirm, disabled, ...text }: PopconfirmText & { children: ReactElement; onConfirm: () => void | Promise<unknown>; disabled?: boolean }) {
  const wrap = useRef<HTMLSpanElement>(null);
  const [anchor, setAnchor] = useState<Element | null>(null);
  const done = (ok: boolean) => {
    setAnchor(null);
    if (ok) void onConfirm();
  };
  return (
    <span
      ref={wrap}
      className="popconfirm-anchor"
      onClickCapture={(e) => {
        const target = wrap.current?.firstElementChild;
        // Clicks in the question itself (a portal, but inside in React's tree) are its own.
        if (disabled || !target || !target.contains(e.target as Node) || (target as HTMLButtonElement).disabled) return;
        e.preventDefault();
        e.stopPropagation();
        setAnchor(anchor ? null : target);
      }}
    >
      {children}
      {anchor && <PopconfirmBox anchor={anchor} {...text} onDone={done} />}
    </span>
  );
}

export function Empty({ icon, title, children }: { icon: string; title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <div className="empty-icon">
        <Icon name={icon} size={34} />
      </div>
      <h3>{title}</h3>
      {children}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Alert

const ALERT_ICON = { info: "info", ok: "check", warn: "warn", bad: "alert" } as const;

/**
 * A line in a state colour inside the page or a dialog: something to know
 * before going on (info), done (ok), a warning (warn), a failure (bad).
 * Its icon, its text, a "?" for the details, one action, and ✕ when it can
 * be put away. Not for results of what was just done: that is a Toast.
 */
export function Alert({
  tone = "info",
  icon,
  children,
  hint,
  action,
  onClose,
  className,
}: {
  tone?: "info" | "ok" | "warn" | "bad";
  /** Another icon than the tone's; null: none. */
  icon?: string | null;
  children: ReactNode;
  /** The details, behind a "?" after the text. */
  hint?: string;
  /** One button (or link) at the end. */
  action?: ReactNode;
  /** Shows ✕: the user can put it away. */
  onClose?: () => void;
  className?: string;
}) {
  const t = useT();
  const shown = icon === undefined ? ALERT_ICON[tone] : icon;
  return (
    <div className={`banner banner-${tone} alert${className ? ` ${className}` : ""}`} role={tone === "bad" || tone === "warn" ? "alert" : "status"}>
      {shown && (
        <span className="alert-icon">
          <Icon name={shown} size={17} />
        </span>
      )}
      <div className="alert-text">
        {children}
        {hint && <Hint text={hint} />}
      </div>
      {action && <div className="alert-action">{action}</div>}
      {onClose && (
        <button className="icon-btn alert-close" onClick={onClose} aria-label={t.common.close} title={t.common.close}>
          <Icon name="x" size={15} />
        </button>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Modal and Drawer

/**
 * How a dialog may be put away besides its own buttons:
 * - "normal" (the default): ✕ and Escape. A click beside it does nothing,
 *   so a stray click never loses a choice or a flow half done.
 * - "light": a click beside it too. Only for things that show and change
 *   nothing until a choice is made (a screenshot, a list whose rows act on
 *   their own).
 * - "locked": only its own buttons (a question that must be answered).
 * While it is busy (a footer button is working, or `busy`), nothing puts it
 * away: not ✕, not Escape, not a click beside it.
 */
export type Dismiss = "normal" | "light" | "locked";

function useDialog({ onClose, dismiss, busy: busyProp }: { onClose: () => void; dismiss: Dismiss; busy?: boolean }) {
  const [held, setHeld] = useState(0);
  const busy = !!busyProp || held > 0;
  const canClose = !busy && dismiss !== "locked";
  const isTop = useLayer(true, canClose ? onClose : null);
  const hold = useCallback((n: number) => setHeld((h) => Math.max(0, h + n)), []);
  const body = useMemo(() => ({ footer: false, busy, hold }), [busy, hold]);
  const foot = useMemo(() => ({ footer: true, busy, hold }), [busy, hold]);
  const root = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  useLeaveGhost(root);
  // Focus moves into the dialog (unless something in it took it) and back
  // after, to what had it when the dialog opened (read on the first render).
  const opener = useRef(typeof document === "undefined" ? null : (document.activeElement as HTMLElement | null));
  useEffect(() => {
    if (!box.current?.contains(document.activeElement)) box.current?.focus({ preventScroll: true });
    return () => {
      const before = opener.current;
      if (!before || before === document.body || box.current?.isConnected) return;
      // A frame later: the Button that opened it may still be busy (disabled) now.
      window.requestAnimationFrame(() => {
        const active = document.activeElement;
        if (before.isConnected && (!active || active === document.body)) before.focus({ preventScroll: true });
      });
    };
  }, []);
  const outside = (e: React.MouseEvent) => {
    if (e.target === e.currentTarget && dismiss === "light" && canClose && isTop()) onClose();
  };
  // Tab stays inside the dialog.
  const trap = (e: React.KeyboardEvent) => {
    if (e.key !== "Tab" || !box.current) return;
    const all = [...box.current.querySelectorAll<HTMLElement>("button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex='-1'])")].filter(
      (el) => el.getClientRects().length > 0,
    );
    if (all.length === 0) return;
    const first = all[0];
    const last = all[all.length - 1];
    if (e.shiftKey && (document.activeElement === first || document.activeElement === box.current)) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  };
  return { busy, canClose, body, foot, root, box, outside, trap };
}

type DialogProps = {
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  /** How it may be put away besides its buttons (see Dismiss). */
  dismiss?: Dismiss;
  /** Working: nothing puts it away. A footer Button that is working does the same by itself. */
  busy?: boolean;
  /** More classes on the dialog box. */
  className?: string;
};

/**
 * A dialog over the page, for a decision that blocks (overwriting saves,
 * deleting) and flows of a few steps (sending saves to another version,
 * taking a game over from Steam Cloud). One title, the body, the footer's
 * buttons (one primary).
 */
export function Modal({ title, onClose, children, wide, footer, dismiss = "normal", busy, className }: DialogProps & { wide?: boolean }) {
  const t = useT();
  const id = useId();
  const d = useDialog({ onClose, dismiss, busy });
  return (
    <div ref={d.root} className="modal-backdrop" onMouseDown={d.outside}>
      <div
        ref={d.box}
        className={`modal${wide ? " modal-wide" : ""}${className ? ` ${className}` : ""}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby={id}
        aria-busy={d.busy || undefined}
        tabIndex={-1}
        onKeyDown={d.trap}
      >
        <div className="modal-head">
          <h2 id={id}>{title}</h2>
          {dismiss !== "locked" && (
            <button className="icon-btn modal-close" onClick={() => d.canClose && onClose()} disabled={d.busy} aria-label={t.common.close} title={t.common.close}>
              <Icon name="x" />
            </button>
          )}
        </div>
        <DialogCtx.Provider value={d.body}>
          <div className="modal-body">{children}</div>
        </DialogCtx.Provider>
        {footer && (
          <DialogCtx.Provider value={d.foot}>
            <div className="modal-foot">{footer}</div>
          </DialogCtx.Provider>
        )}
      </div>
    </div>
  );
}

/**
 * A panel sliding in at the window's right, for secondary detail and
 * pickers that act at once while the page stays in view (choosing a
 * game's artwork). Put away like a "light" Modal by default.
 */
export function Drawer({ title, onClose, children, footer, dismiss = "light", busy, className, width }: DialogProps & { width?: number }) {
  const t = useT();
  const id = useId();
  const d = useDialog({ onClose, dismiss, busy });
  return (
    <div ref={d.root} className="drawer-backdrop" onMouseDown={d.outside}>
      <aside
        ref={d.box}
        className={`drawer${className ? ` ${className}` : ""}`}
        style={width ? { width: `min(${width}px, calc(100vw - 48px))` } : undefined}
        role="dialog"
        aria-modal="true"
        aria-labelledby={id}
        aria-busy={d.busy || undefined}
        tabIndex={-1}
        onKeyDown={d.trap}
      >
        <div className="drawer-head">
          <h2 id={id}>{title}</h2>
          {dismiss !== "locked" && (
            <button className="icon-btn modal-close" onClick={() => d.canClose && onClose()} disabled={d.busy} aria-label={t.common.close} title={t.common.close}>
              <Icon name="x" />
            </button>
          )}
        </div>
        <DialogCtx.Provider value={d.body}>
          <div className="drawer-body">{children}</div>
        </DialogCtx.Provider>
        {footer && (
          <DialogCtx.Provider value={d.foot}>
            <div className="drawer-foot">{footer}</div>
          </DialogCtx.Provider>
        )}
      </aside>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Path settings

/** Same Windows path, ignoring case, slash direction and a trailing slash. */
export function samePath(a: string | null | undefined, b: string | null | undefined): boolean {
  const norm = (p: string) => p.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
  return !!a && !!b && norm(a) === norm(b);
}

export interface PathChoice {
  path: string;
  label?: string;
  note?: string;
}

/**
 * A path the user can change: shows it with "Quick scan" (look for it on
 * this PC) and "Choose again…" (a file / folder dialog) next to it. A scan
 * that finds several places lists them under the field to pick from.
 */
export function PathField({
  path,
  empty,
  badge,
  onScan,
  onPick,
  scanText,
  pickText,
  choices,
  choicesText,
  onChoose,
  children,
}: {
  path: string | null;
  /** Shown when there is no path. */
  empty?: ReactNode;
  badge?: ReactNode;
  onScan?: () => Promise<unknown>;
  onPick?: () => Promise<unknown>;
  scanText?: string;
  pickText?: string;
  /** What the last scan found. */
  choices?: PathChoice[] | null;
  choicesText?: string;
  onChoose?: (c: PathChoice) => Promise<unknown>;
  /** More buttons after scan / pick. */
  children?: ReactNode;
}) {
  const t = useT();
  const p = t.pathField;
  return (
    <div className="path-field">
      {(path || empty) && (
        <div className="path-field-value">
          {path ? <code className="path">{path}</code> : <span className="muted">{empty}</span>}
          {badge}
        </div>
      )}
      {(onScan || onPick || children) && (
        <div className="row">
          {onScan && (
            <Button small icon="search" onClick={onScan}>
              {scanText ?? p.scan}
            </Button>
          )}
          {onPick && (
            <Button small icon="folder" onClick={onPick}>
              {pickText ?? (path ? p.repick : p.pick)}
            </Button>
          )}
          {children}
        </div>
      )}
      {choices && choices.length > 0 && (
        <div className="path-choices">
          <span className="muted small">{choicesText ?? p.found}</span>
          {choices.map((c) => (
            <button
              key={c.path}
              className={`path-choice${samePath(c.path, path) ? " on" : ""}`}
              onClick={() => !samePath(c.path, path) && onChoose?.(c)}
              disabled={!onChoose}
            >
              {c.label && <b>{c.label}</b>}
              <code>{c.path}</code>
              {samePath(c.path, path) ? <span className="badge badge-ok">{p.current}</span> : c.note && <span className="badge badge-muted">{c.note}</span>}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Toasts + confirm / prompt dialogs

/** What a toast offers to do about what it reports (undo). */
export interface ToastAction {
  label: string;
  run: () => void | Promise<unknown>;
}
type Toast = { id: number; text: string; tone: "ok" | "info" | "warn" | "bad"; action?: ToastAction; leaving?: boolean };
type Ask = {
  title: string;
  text: ReactNode;
  confirm: string;
  danger?: boolean;
  input?: { placeholder: string; value: string };
  /** Asked as a Popconfirm at this control. */
  anchor?: Element | null;
  resolve: (v: string | null) => void;
};

interface UiApi {
  toast: (text: string, tone?: Toast["tone"], action?: ToastAction) => void;
  /**
   * Asks first. A Modal; with `anchor` (the control that asks, e.g.
   * `focusAnchor()` for the button just pressed) a Popconfirm at it, for
   * surprising but harmless actions (docs/ui-design.md §3).
   */
  confirm: (o: { title: string; text: ReactNode; confirm?: string; danger?: boolean; anchor?: Element | null }) => Promise<boolean>;
  prompt: (o: { title: string; text: ReactNode; placeholder?: string; value?: string; confirm?: string }) => Promise<string | null>;
}

const UiCtx = createContext<UiApi | null>(null);

export function useUi(): UiApi {
  const v = useContext(UiCtx);
  if (!v) throw new Error("UiProvider missing");
  return v;
}

/** At most this many toasts at once; a new one pushes the oldest out. */
const MAX_TOASTS = 4;
const TOAST_ICON = { ok: "check", info: "info", warn: "warn", bad: "alert" } as const;

/** One toast: goes by itself (a thin line shows how soon); the pointer on it holds it. */
function ToastView({ toast, onDone }: { toast: Toast; onDone: (id: number) => void }) {
  const t = useT();
  // One that can be undone stays long enough to be read and reached.
  const life = toast.action ? 10000 : toast.tone === "bad" ? 9000 : 4500;
  const left = useRef(life);
  const [held, setHeld] = useState(false);
  useEffect(() => {
    if (held || toast.leaving) return;
    const start = Date.now();
    const timer = window.setTimeout(() => onDone(toast.id), Math.max(1200, left.current));
    return () => {
      window.clearTimeout(timer);
      left.current -= Date.now() - start;
    };
  }, [held, toast.leaving, toast.id, onDone]);
  return (
    <div
      data-id={toast.id}
      className={`toast toast-${toast.tone}${toast.leaving ? " leaving" : ""}`}
      role={toast.tone === "bad" ? "alert" : "status"}
      onMouseEnter={() => setHeld(true)}
      onMouseLeave={() => setHeld(false)}
    >
      <span className="toast-icon">
        <Icon name={TOAST_ICON[toast.tone]} size={16} />
      </span>
      <span className="toast-text">{toast.text}</span>
      {toast.action && (
        <button
          className="toast-action"
          onClick={() => {
            onDone(toast.id);
            void toast.action?.run();
          }}
        >
          {toast.action.label}
        </button>
      )}
      <button className="icon-btn toast-close" onClick={() => onDone(toast.id)} aria-label={t.common.close}>
        <Icon name="x" size={14} />
      </button>
      <i className="toast-life" style={{ animationDuration: `${life}ms` }} />
    </div>
  );
}

/** The toasts, newest at the bottom; the others glide to their new places. */
function Toasts({ toasts, onDone }: { toasts: Toast[]; onDone: (id: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const tops = useRef(new Map<string, number>());
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const next = new Map<string, number>();
    const still = reducedMotion();
    for (const child of Array.from(el.children) as HTMLElement[]) {
      const id = child.dataset.id ?? "";
      const top = child.offsetTop;
      next.set(id, top);
      const before = tops.current.get(id);
      if (!still && before !== undefined && before !== top && typeof child.animate === "function")
        child.animate([{ transform: `translateY(${before - top}px)` }, { transform: "translateY(0)" }], { duration: 240, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
    }
    tops.current = next;
  }, [toasts]);
  return (
    <div ref={box} className="toasts" aria-live="polite">
      {toasts.map((t) => (
        <ToastView key={t.id} toast={t} onDone={onDone} />
      ))}
    </div>
  );
}

export function UiProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [input, setInput] = useState("");
  const seq = useRef(0);
  const t = useT();

  const dismiss = useCallback((id: number) => {
    setToasts((all) => all.map((x) => (x.id === id ? { ...x, leaving: true } : x)));
    window.setTimeout(() => setToasts((all) => all.filter((x) => x.id !== id)), reducedMotion() ? 0 : LEAVE_MS);
  }, []);

  const toast = useCallback((text: string, tone: Toast["tone"] = "ok", action?: ToastAction) => {
    const id = ++seq.current;
    setToasts((all) => [...all, { id, text, tone, action }]);
  }, []);

  // Too many on screen: the oldest goes.
  useEffect(() => {
    const live = toasts.filter((x) => !x.leaving);
    if (live.length > MAX_TOASTS) dismiss(live[0].id);
  }, [toasts, dismiss]);

  // The open dialog. A new one replaces it, and the replaced one counts as
  // cancelled: its caller must not wait forever.
  const asking = useRef<Ask | null>(null);
  const show = useCallback((a: Ask) => {
    const before = asking.current;
    asking.current = a;
    setAsk(a);
    before?.resolve(null);
  }, []);

  const confirm = useCallback<UiApi["confirm"]>(
    (o) =>
      new Promise((resolve) =>
        show({
          title: o.title,
          text: o.text,
          confirm: o.confirm ?? msg().common.ok,
          danger: o.danger,
          anchor: o.anchor,
          resolve: (v) => resolve(v !== null),
        }),
      ),
    [show],
  );

  const prompt = useCallback<UiApi["prompt"]>(
    (o) =>
      new Promise((resolve) => {
        setInput(o.value ?? "");
        show({
          title: o.title,
          text: o.text,
          confirm: o.confirm ?? msg().common.ok,
          input: { placeholder: o.placeholder ?? "", value: o.value ?? "" },
          resolve,
        });
      }),
    [show],
  );

  // One object for the provider's lifetime: pages list `ui` in effect
  // dependencies, and a new object on every toast re-ran those effects, so a
  // failing load toasted, re-ran, and toasted again without end.
  const value = useMemo(() => ({ toast, confirm, prompt }), [toast, confirm, prompt]);

  const close = (v: string | null) => {
    const a = asking.current;
    if (!a) return;
    asking.current = null;
    setAsk(null);
    a.resolve(v);
  };

  const anchored = !!ask?.anchor && ask.anchor.isConnected && !ask.input;

  return (
    <UiCtx.Provider value={value}>
      {children}
      <Toasts toasts={toasts} onDone={dismiss} />
      <TooltipLayer />
      {ask && anchored && (
        <PopconfirmBox anchor={ask.anchor!} title={ask.title} text={ask.text} confirm={ask.confirm} danger={ask.danger} onDone={(ok) => close(ok ? "" : null)} />
      )}
      {ask && !anchored && (
        <Modal
          title={ask.title}
          onClose={() => close(null)}
          footer={
            <>
              <Button kind="ghost" onClick={() => close(null)}>
                {t.common.cancel}
              </Button>
              <Button kind={ask.danger ? "danger" : "primary"} onClick={() => close(ask.input ? input : "")}>
                {ask.confirm}
              </Button>
            </>
          }
        >
          <div className="ask-text">{ask.text}</div>
          {ask.input && (
            <input
              className="input"
              autoFocus
              placeholder={ask.input.placeholder}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && close(input)}
            />
          )}
        </Modal>
      )}
    </UiCtx.Provider>
  );
}
