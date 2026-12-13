// The interface's basic parts and its overlays (docs/ui-design.md §3):
// Toast (results, undo), Tooltip (names on hover; Hint is its "?"),
// Popconfirm (a small anchored question), Modal (blocking decisions and
// flows), Alert (an inline line in a state colour), Drawer (secondary detail
// beside the page). Everything that floats shares one stack, so Escape and
// clicks outside reach only the top layer.
import {
  Activity,
  AlertCircle,
  AlertTriangle,
  Archive,
  ArrowDown,
  ArrowLeftRight,
  ArrowRight,
  ArrowUp,
  ArrowUpDown,
  Bookmark,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Clock,
  Cloud,
  CloudOff,
  Copy,
  Crosshair,
  Download,
  Eye,
  EyeOff,
  FileText,
  Flag,
  Folder,
  FolderOpen,
  Gamepad2,
  GitBranch,
  GitCommitHorizontal,
  GitMerge,
  HardDrive,
  Image,
  Info,
  Laptop,
  LayoutGrid,
  Library,
  Link2,
  List,
  Lock,
  MessageCircle,
  Monitor,
  MoreHorizontal,
  PanelLeftClose,
  PanelLeftOpen,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Star,
  Trash2,
  Trophy,
  Unlink2,
  Wrench,
  Unlock,
  Upload,
  X,
  Pin,
  SquareCheck,
  type LucideIcon,
} from "lucide-react";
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
// Icons: Lucide for standard UI glyphs + bespoke hardware/platform shapes

const lucideIcons: Record<string, LucideIcon> = {
  grid: LayoutGrid,
  list: List,
  plus: Plus,
  sync: RefreshCw,
  cloud: Cloud,
  /** Kept nowhere by Ludonimbus (a Steam game set to 「不备份」). */
  "cloud-off": CloudOff,
  upload: Upload,
  download: Download,
  folder: Folder,
  "folder-open": FolderOpen,
  settings: Settings,
  devices: Monitor,
  library: Library,
  gamepad: Gamepad2,
  back: ChevronLeft,
  lock: Lock,
  unlock: Unlock,
  trash: Trash2,
  restore: RotateCcw,
  edit: Pencil,
  warn: AlertTriangle,
  info: Info,
  alert: AlertCircle,
  check: Check,
  "check-circle": CheckCircle2,
  x: X,
  search: Search,
  play: Play,
  star: Star,
  locate: Crosshair,
  copy: Copy,
  clock: Clock,
  sliders: SlidersHorizontal,
  image: Image,
  transfer: ArrowLeftRight,
  link: Link2,
  /** The community (Discord) in About. */
  chat: MessageCircle,
  more: MoreHorizontal,
  chevron: ChevronRight,
  down: ChevronDown,
  arrow: ArrowRight,
  "arrow-up": ArrowUp,
  "arrow-down": ArrowDown,
  file: FileText,
  shield: ShieldCheck,
  "dev-desktop": Monitor,
  "dev-laptop": Laptop,
  drive: HardDrive,
  eye: Eye,
  "eye-off": EyeOff,
  sparkles: Sparkles,
  "sidebar-close": PanelLeftClose,
  "sidebar-open": PanelLeftOpen,
  trophy: Trophy,
  archive: Archive,
  sort: ArrowUpDown,
  swap: ArrowUpDown,
  activity: Activity,
  "git-branch": GitBranch,
  "git-commit": GitCommitHorizontal,
  "git-merge": GitMerge,
  bookmark: Bookmark,
  unlink: Unlink2,
  wrench: Wrench,
  pin: Pin,
  select: SquareCheck,
  /** Report a problem (ReportDialog). */
  flag: Flag,
};

const paths: Record<string, ReactNode> = {
  steam: (
    <>
      <circle cx="12" cy="12" r="9" />
      <circle cx="15" cy="9" r="2.5" />
      <path d="M3.5 14.5l5 2a3 3 0 0 0 5-2.3l1.5-3" />
    </>
  ),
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

export function Icon({ name, size = 18 }: { name: keyof typeof paths | keyof typeof lucideIcons | string; size?: number }) {
  const L = lucideIcons[name];
  if (L) {
    return <L size={size} strokeWidth={1.75} aria-hidden className="ic" />;
  }
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.75}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
      className="ic"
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

/**
 * A dropdown under its button (「平台 ▾」, 「收藏夹 ▾」): closes on a click
 * outside `ref` and on Escape, unless something it opened is on top of it
 * (a question, a name being typed). `--room` on `ref` is the height left
 * under the button, for a list that scrolls rather than leave the window.
 */
export function useDropdown() {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const isTop = useLayer(open, () => setOpen(false));
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => {
      if (isTop() && !ref.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open, isTop]);
  useLayoutEffect(() => {
    if (!open) return;
    const measure = () => {
      const el = ref.current;
      el?.style.setProperty("--room", `${Math.round(window.innerHeight - el.getBoundingClientRect().bottom - 18)}px`);
    };
    measure();
    // In a low window with little room there: the page moves up as far as the list needs.
    ref.current?.querySelector(".popover")?.scrollIntoView({ block: "nearest" });
    window.addEventListener("resize", measure);
    window.addEventListener("scroll", measure, true);
    return () => {
      window.removeEventListener("resize", measure);
      window.removeEventListener("scroll", measure, true);
    };
  }, [open]);
  return { open, setOpen, ref };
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

/** What a floating box is placed against: an element, or a point (a right click). */
type Anchor = Pick<Element, "getBoundingClientRect">;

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
  anchor: Anchor;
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

/** Button that shows a spinner while its async handler runs, preventing double-submit synchronously. */
export function Button({ children, onClick, kind = "secondary", icon, disabled, small, title, busyText }: BtnProps) {
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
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
    if (!onClick || busyRef.current || disabled) return;
    const r = onClick();
    if (r instanceof Promise) {
      busyRef.current = true;
      setBusy(true);
      try {
        await r;
      } finally {
        busyRef.current = false;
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

/**
 * A button that is only an icon: its name shows on hover and is what a
 * screen reader says. As `Button`, it spins while an async action runs and
 * can't be clicked again until it is done.
 */
export function IconButton({ icon, title, onClick, disabled }: { icon: string; title: string; onClick: () => unknown; disabled?: boolean }) {
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => void (mounted.current = false);
  }, []);
  const click = async () => {
    if (busy || disabled) return;
    const r = onClick();
    if (!(r instanceof Promise)) return;
    setBusy(true);
    try {
      await r;
    } finally {
      if (mounted.current) setBusy(false);
    }
  };
  return (
    <button type="button" className="icon-btn" onClick={click} disabled={disabled || busy} title={title} aria-label={title} aria-busy={busy || undefined}>
      {busy ? <span className="spinner" /> : <Icon name={icon} size={15} />}
    </button>
  );
}

/** `label`: what it switches, where no text beside it says so (a column of switches). */
export function Toggle({ checked, onChange, disabled, label }: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean; label?: string }) {
  return (
    <button
      type="button"
      className={`toggle${checked ? " on" : ""}`}
      onClick={() => !disabled && onChange(!checked)}
      disabled={disabled}
      role="switch"
      aria-checked={checked}
      aria-label={label}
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
 * grid, lines of text, the save library's covers. They shimmer a few times,
 * then hold still.
 */
export function Skeleton({ kind = "row", count = 3 }: { kind?: "row" | "card" | "line" | "cover"; count?: number }) {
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
  /** The main action (what a click on the thing itself does): said first, in bold. */
  primary?: boolean;
}

/** The rows of a menu, floating at `anchor`. Arrow keys move through them; Tab leaves. */
function MenuList({
  anchor,
  items,
  listRef,
  onClose,
  align = "end",
  gap = 6,
}: {
  anchor: Anchor;
  items: MenuItem[];
  listRef: RefObject<HTMLDivElement>;
  /** `refocus`: the keyboard goes back to what opened the menu. */
  onClose: (refocus: boolean) => void;
  align?: "start" | "end";
  gap?: number;
}) {
  const arrows = (e: React.KeyboardEvent) => {
    if (e.key === "Tab") return onClose(false);
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp" && e.key !== "Home" && e.key !== "End") return;
    e.preventDefault();
    const all = [...(listRef.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const i = all.indexOf(document.activeElement as HTMLButtonElement);
    const next = e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : (i + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length;
    all[next]?.focus();
  };
  return (
    <Floating anchor={anchor} boxRef={listRef} prefer="bottom" align={align} gap={gap} className="menu" role="menu" onKeyDown={arrows}>
      {items.map((it) => (
        <button
          key={it.label}
          role="menuitem"
          className={`menu-item${it.danger ? " danger" : ""}${it.divider ? " divider" : ""}${it.primary ? " primary" : ""}`}
          disabled={it.disabled}
          title={it.title}
          onClick={() => {
            // Back on what opened it first: a Popconfirm the action asks points at it.
            onClose(true);
            void it.onClick();
          }}
        >
          <span className="menu-mark">{it.checked ? <Icon name="check" size={14} /> : it.icon ? <Icon name={it.icon} size={15} /> : null}</span>
          <span className="menu-label">{it.label}</span>
          {it.hint && <Hint text={it.hint} />}
        </button>
      ))}
    </Floating>
  );
}

/** Closes a menu on a click outside it, a resize or a scroll; puts the keyboard on its first row. */
function useMenuDismiss(open: boolean, listRef: RefObject<HTMLDivElement>, inside: (target: Node) => boolean, isTop: () => boolean, close: (refocus: boolean) => void) {
  const insideRef = useRef(inside);
  insideRef.current = inside;
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => {
      if (isTop() && !listRef.current?.contains(e.target as Node) && !insideRef.current(e.target as Node)) close(false);
    };
    const away = () => close(false);
    document.addEventListener("mousedown", down);
    window.addEventListener("resize", away);
    window.addEventListener("scroll", away, true);
    const first = window.requestAnimationFrame(() => listRef.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus({ preventScroll: true }));
    return () => {
      window.cancelAnimationFrame(first);
      document.removeEventListener("mousedown", down);
      window.removeEventListener("resize", away);
      window.removeEventListener("scroll", away, true);
    };
  }, [open, isTop, close, listRef]);
}

/** Where a context menu opens: the pointer, and what gets the keyboard back when it closes. */
export interface MenuAt {
  x: number;
  y: number;
  from: HTMLElement | null;
}

/**
 * Where to open a context menu for this event: at the pointer, or on the
 * element itself when the keyboard asked (Shift+F10, the menu key).
 */
export function menuAt(e: React.MouseEvent<HTMLElement>): MenuAt {
  const el = e.currentTarget;
  if (e.clientX === 0 && e.clientY === 0) {
    const r = el.getBoundingClientRect();
    return { x: Math.round(r.left + Math.min(r.width / 2, 48)), y: Math.round(r.top + Math.min(r.height / 2, 48)), from: el };
  }
  return { x: e.clientX, y: e.clientY, from: el };
}

/**
 * The menu of a right click (or Shift+F10): the same rows a "more" button
 * opens, at the pointer. Its owner renders it while there is a place for it.
 */
export function ContextMenu({ at, items, onClose }: { at: MenuAt; items: MenuItem[]; onClose: () => void }) {
  const list = useRef<HTMLDivElement>(null);
  const anchor = useMemo<Anchor>(() => ({ getBoundingClientRect: () => new DOMRect(at.x, at.y, 0, 0) }), [at.x, at.y]);
  const close = useCallback(
    (refocus: boolean) => {
      if (refocus) at.from?.focus({ preventScroll: true });
      onClose();
    },
    [at.from, onClose],
  );
  const isTop = useLayer(true, () => close(true));
  useMenuDismiss(true, list, () => false, isTop, close);
  if (items.length === 0) return null;
  return <MenuList anchor={anchor} items={items} listRef={list} onClose={close} align="start" gap={2} />;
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
  useMenuDismiss(open, list, (target) => !!btn.current?.contains(target), isTop, close);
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
      {open && btn.current && <MenuList anchor={btn.current} items={items} listRef={list} onClose={close} />}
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
// BulkBar

/**
 * The bar of a choice of several things (「选择」: games in the save library,
 * saves of a game): glass, stuck to the bottom of what it belongs to while
 * the choice is open. How many are chosen, all or none, the actions
 * (`children`, buttons), and ✕ or Escape to stop choosing. While an action
 * runs (`busy`) it stays.
 */
export function BulkBar({
  count,
  total,
  onAll,
  onNone,
  onClose,
  busy,
  children,
}: {
  count: number;
  /** How many there are to choose from: "all" when every one is chosen. */
  total: number;
  onAll: () => void;
  onNone: () => void;
  onClose: () => void;
  busy?: boolean;
  children: ReactNode;
}) {
  const t = useT();
  useLayer(true, busy ? null : onClose);
  const all = total > 0 && count >= total;
  return (
    <div className="bulk-bar" role="toolbar" aria-label={t.bulk.label}>
      <span className="bulk-count">{t.bulk.chosen(count)}</span>
      <button className="link" onClick={all ? onNone : onAll} disabled={busy || total === 0}>
        {all ? t.bulk.none : t.bulk.all}
      </button>
      <span className="bulk-sep" aria-hidden />
      <div className="bulk-actions">{children}</div>
      <button className="icon-btn" onClick={onClose} disabled={busy} title={t.bulk.close} aria-label={t.bulk.close}>
        <Icon name="x" size={16} />
      </button>
    </div>
  );
}

/** A box to tick in front of a row or under a card while choosing several: not a form control, the row is what is clicked. */
export function Tick({ on }: { on: boolean }) {
  return (
    <span className={`tick${on ? " on" : ""}`} aria-hidden>
      {on && <Icon name="check" size={12} />}
    </span>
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

/** A path here that opens in the file manager with a click. */
export function PathLink({ path, onOpen }: { path: string; onOpen: () => unknown }) {
  const t = useT();
  return (
    <button type="button" className="path path-open" title={t.pathField.open} onClick={() => onOpen()}>
      <span>{path}</span>
      <Icon name="folder-open" size={15} />
    </button>
  );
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
  onOpen,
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
  /** The path is there: a click on it shows it in the file manager. */
  onOpen?: () => unknown;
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
          {path ? onOpen ? <PathLink path={path} onOpen={onOpen} /> : <code className="path">{path}</code> : <span className="muted">{empty}</span>}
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
export type Toast = {
  id: number;
  text: string;
  tone: "ok" | "info" | "warn" | "bad";
  action?: ToastAction;
  /** Something to read and then do (`ui.note`), not only a result. */
  note?: boolean;
  /** When it was said (`performance.now()`). */
  at: number;
  leaving?: boolean;
};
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
   * Says what to do next (where to find what was installed, a command to
   * run): shown like a toast, but long enough to read and do it; the big
   * screen keeps it until it is put away.
   */
  note: (text: string, tone?: Toast["tone"]) => void;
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

/** What `toast` and `note` said, for whoever shows it. */
const ToastsCtx = createContext<{ toasts: Toast[]; dismiss: (id: number) => void; take: () => () => void } | null>(null);

/** Show the messages in place of the corner, as long as the caller is there (the big screen, handheld/Notices.tsx). */
export function useToasts() {
  const v = useContext(ToastsCtx);
  if (!v) throw new Error("UiProvider missing");
  const { take } = v;
  useLayoutEffect(() => take(), [take]);
  return v;
}

/** At most this many toasts at once; a new one pushes the oldest out. */
const MAX_TOASTS = 4;
export const TOAST_ICON = { ok: "check", info: "info", warn: "warn", bad: "alert" } as const;

/** One toast: goes by itself (a thin line shows how soon); the pointer on it holds it. */
function ToastView({ toast, onDone }: { toast: Toast; onDone: (id: number) => void }) {
  const t = useT();
  // One that can be undone stays long enough to be read and reached, one that says what to do until it is done.
  const life = toast.note ? 20000 : toast.action ? 10000 : toast.tone === "bad" ? 9000 : 4500;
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
  // Shown by a view of its own (`useToasts`), not in the corner.
  const [taken, setTaken] = useState(0);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [input, setInput] = useState("");
  const seq = useRef(0);
  const t = useT();

  const dismiss = useCallback((id: number) => {
    setToasts((all) => all.map((x) => (x.id === id ? { ...x, leaving: true } : x)));
    window.setTimeout(() => setToasts((all) => all.filter((x) => x.id !== id)), reducedMotion() ? 0 : LEAVE_MS);
  }, []);

  const say = useCallback((x: Pick<Toast, "text" | "tone" | "action" | "note">) => {
    const id = ++seq.current;
    setToasts((all) => [...all, { ...x, id, at: performance.now() }]);
  }, []);
  const toast = useCallback<UiApi["toast"]>((text, tone = "ok", action) => say({ text, tone, action }), [say]);
  const note = useCallback<UiApi["note"]>((text, tone = "ok") => say({ text, tone, note: true }), [say]);
  const take = useCallback(() => {
    setTaken((n) => n + 1);
    return () => setTaken((n) => n - 1);
  }, []);

  // Too many in the corner: the oldest goes.
  useEffect(() => {
    const live = toasts.filter((x) => !x.leaving);
    if (!taken && live.length > MAX_TOASTS) dismiss(live[0].id);
  }, [toasts, taken, dismiss]);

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
  const value = useMemo(() => ({ toast, note, confirm, prompt }), [toast, note, confirm, prompt]);
  const said = useMemo(() => ({ toasts, dismiss, take }), [toasts, dismiss, take]);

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
      <ToastsCtx.Provider value={said}>{children}</ToastsCtx.Provider>
      {!taken && <Toasts toasts={toasts} onDone={dismiss} />}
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
