import * as Dialog from "@radix-ui/react-dialog";
import * as DropdownMenu from "@radix-ui/react-dropdown-menu";
import * as Tooltip from "@radix-ui/react-tooltip";
import {
  AlertTriangle,
  ArrowDown,
  ArrowLeftRight,
  ArrowRight,
  ArrowUp,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Clock,
  Cloud,
  Crosshair,
  Download,
  FileText,
  Folder,
  HardDrive,
  Image,
  Info,
  Laptop,
  LayoutGrid,
  Library,
  Link2,
  List,
  Lock,
  Monitor,
  MoreHorizontal,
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
  Unlock,
  Upload,
  X,
  type LucideIcon,
} from "lucide-react";
import { createContext, ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { msg, useT } from "../i18n";

// ---------------------------------------------------------------------------
// Icons: Lucide for standard UI glyphs + bespoke hardware/platform shapes

const lucideIcons: Record<string, LucideIcon> = {
  grid: LayoutGrid,
  list: List,
  plus: Plus,
  sync: RefreshCw,
  cloud: Cloud,
  upload: Upload,
  download: Download,
  folder: Folder,
  settings: Settings,
  devices: Monitor,
  library: Library,
  back: ChevronLeft,
  lock: Lock,
  unlock: Unlock,
  trash: Trash2,
  restore: RotateCcw,
  edit: Pencil,
  warn: AlertTriangle,
  check: Check,
  "check-circle": CheckCircle2,
  x: X,
  search: Search,
  play: Play,
  star: Star,
  locate: Crosshair,
  clock: Clock,
  sliders: SlidersHorizontal,
  image: Image,
  transfer: ArrowLeftRight,
  link: Link2,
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
  info: Info,
  sparkles: Sparkles,
};

const customPaths: Record<string, ReactNode> = {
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

export function Icon({ name, size = 17 }: { name: string; size?: number }) {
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
      {customPaths[name]}
    </svg>
  );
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
  type?: "button" | "submit";
};

/**
 * Button that prevents double-submission synchronously (via ref lock) and
 * displays an inline spinner while its async handler runs.
 */
export function Button({ children, onClick, kind = "secondary", icon, disabled, small, title, busyText, type = "button" }: BtnProps) {
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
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
  return (
    <button
      type={type}
      className={`btn btn-${kind}${small ? " btn-sm" : ""}${busy ? " is-busy" : ""}`}
      onClick={click}
      disabled={disabled || busy}
      aria-busy={busy || undefined}
      title={title}
    >
      {busy ? <span className="spinner" /> : icon ? <Icon name={icon} size={small ? 14 : 16} /> : null}
      {busy && busyText ? busyText : children}
    </button>
  );
}

export function Toggle({ checked, onChange, disabled }: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <button
      type="button"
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
  return <span className="spinner" aria-hidden />;
}

/**
 * A "?" beside a title: what the thing is for, shown on hover or keyboard focus.
 * Backed by Radix Tooltip so positioning never clips on narrow windows.
 */
export function Hint({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  return (
    <Tooltip.Root open={open} onOpenChange={setOpen}>
      <Tooltip.Trigger asChild>
        <button
          type="button"
          className="hint"
          aria-label={text}
          onClick={(e) => {
            e.preventDefault();
            e.stopPropagation();
            setOpen((v) => !v);
          }}
        >
          ?
        </button>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content className="tip" sideOffset={6} collisionPadding={10}>
          {text}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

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
 * Action menu powered by Radix DropdownMenu: portal-rendered, collision-aware,
 * arrow-key navigable, and restores focus to its trigger when closed.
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
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger asChild>
        <button type="button" className={className} title={title} aria-label={title} disabled={disabled}>
          {children ?? <Icon name="more" size={16} />}
        </button>
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content className="menu" align="end" sideOffset={6} collisionPadding={10}>
          {items.map((it) => (
            <div key={it.label}>
              {it.divider && <DropdownMenu.Separator className="menu-sep" />}
              <DropdownMenu.Item
                className={`menu-item${it.danger ? " danger" : ""}`}
                disabled={it.disabled}
                title={it.title}
                onSelect={() => {
                  void it.onClick();
                }}
              >
                <span className="menu-mark">{it.checked ? <Icon name="check" size={14} /> : it.icon ? <Icon name={it.icon} size={15} /> : null}</span>
                <span className="menu-label">{it.label}</span>
                {it.hint && <Hint text={it.hint} />}
              </DropdownMenu.Item>
            </div>
          ))}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

export function Empty({ icon, title, children }: { icon: string; title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <div className="empty-icon">
        <Icon name={icon} size={30} />
      </div>
      <h3>{title}</h3>
      {children}
    </div>
  );
}

/**
 * Shared modal dialog backed by Radix Dialog:
 * - traps Tab focus inside the dialog
 * - Escape closes only the topmost dialog
 * - restores keyboard focus to the trigger element on close
 */
export function Modal({
  title,
  onClose,
  children,
  wide,
  footer,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
  footer?: ReactNode;
}) {
  const t = useT();
  const contentRef = useRef<HTMLDivElement>(null);
  // Restore focus to the trigger element even when the parent conditionally
  // unmounts <Modal /> immediately on close.
  useEffect(() => {
    const prev = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    return () => {
      if (prev && prev.isConnected) {
        requestAnimationFrame(() => {
          if (prev.isConnected) prev.focus({ preventScroll: true });
        });
      }
    };
  }, []);
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="modal-backdrop" />
        <Dialog.Content
          ref={contentRef}
          tabIndex={-1}
          className={`modal${wide ? " modal-wide" : ""}`}
          aria-describedby={undefined}
          onOpenAutoFocus={(e) => {
            const auto = contentRef.current?.querySelector<HTMLElement>("[autofocus]");
            if (auto) {
              e.preventDefault();
              auto.focus();
            } else {
              e.preventDefault();
              contentRef.current?.focus();
            }
          }}
        >
          <div className="modal-head">
            <Dialog.Title asChild>
              <h2>{title}</h2>
            </Dialog.Title>
            <Dialog.Close asChild>
              <button type="button" className="icon-btn" aria-label={t.common.close}>
                <Icon name="x" size={16} />
              </button>
            </Dialog.Close>
          </div>
          <div className="modal-body">{children}</div>
          {footer && <div className="modal-foot">{footer}</div>}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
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
              type="button"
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
type Toast = { id: number; text: string; tone: "ok" | "info" | "warn" | "bad"; action?: ToastAction };
type Ask = {
  title: string;
  text: ReactNode;
  confirm: string;
  danger?: boolean;
  input?: { placeholder: string; value: string };
  resolve: (v: string | null) => void;
};

interface UiApi {
  toast: (text: string, tone?: Toast["tone"], action?: ToastAction) => void;
  confirm: (o: { title: string; text: ReactNode; confirm?: string; danger?: boolean }) => Promise<boolean>;
  prompt: (o: { title: string; text: ReactNode; placeholder?: string; value?: string; confirm?: string }) => Promise<string | null>;
}

const UiCtx = createContext<UiApi | null>(null);

export function useUi(): UiApi {
  const v = useContext(UiCtx);
  if (!v) throw new Error("UiProvider missing");
  return v;
}

export function UiProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [ask, setAsk] = useState<Ask | null>(null);
  const [input, setInput] = useState("");
  const seq = useRef(0);
  const t = useT();

  const toast = useCallback((text: string, tone: Toast["tone"] = "ok", action?: ToastAction) => {
    const id = ++seq.current;
    setToasts((list) => [...list, { id, text, tone, action }]);
    setTimeout(() => setToasts((list) => list.filter((x) => x.id !== id)), action ? 10000 : tone === "bad" ? 9000 : 4500);
  }, []);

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
        show({ title: o.title, text: o.text, confirm: o.confirm ?? msg().common.ok, danger: o.danger, resolve: (v) => resolve(v !== null) }),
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

  const value = useMemo(() => ({ toast, confirm, prompt }), [toast, confirm, prompt]);

  const close = (v: string | null) => {
    const a = asking.current;
    if (!a) return;
    asking.current = null;
    setAsk(null);
    a.resolve(v);
  };

  return (
    <Tooltip.Provider delayDuration={180} skipDelayDuration={120}>
      <UiCtx.Provider value={value}>
        {children}
        <div className="toasts" role="status" aria-live="polite">
          {toasts.map((item) => (
            <div key={item.id} className={`toast toast-${item.tone}`}>
              <Icon name={item.tone === "ok" ? "check-circle" : item.tone === "bad" ? "warn" : item.tone === "warn" ? "warn" : "cloud"} size={16} />
              <span>{item.text}</span>
              {item.action && (
                <button
                  type="button"
                  className="link toast-action"
                  onClick={() => {
                    setToasts((all) => all.filter((x) => x.id !== item.id));
                    void item.action?.run();
                  }}
                >
                  {item.action.label}
                </button>
              )}
              <button
                type="button"
                className="toast-dismiss"
                aria-label={t.common.close}
                onClick={() => setToasts((all) => all.filter((x) => x.id !== item.id))}
              >
                <Icon name="x" size={13} />
              </button>
            </div>
          ))}
        </div>
        {ask && (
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
    </Tooltip.Provider>
  );
}
