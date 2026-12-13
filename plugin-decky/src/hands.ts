// Steam's hands for Ludonimbus (local API 5 and 7, docs/steam-plugin.md), the
// same as the Millennium plugin's frontend/hands.ts, and what Steam runs (API
// 12, the Decky plugin only): what Steam itself says
// about a game's Steam Cloud switch and launch options, and changing them
// when Ludonimbus asks (after the user confirmed it); and (API 7) setting a
// game's artwork changed in Ludonimbus. In Game Mode Steam can't be closed
// to edit its files, so this is how a game is taken over on a Deck.
//
//   - every 2 s the plugin polls the app: it says what it can do and takes
//     the requests waiting for it;
//   - a request is done by reading first (the switch is a toggle, not a
//     setter), changing only what differs, waiting for Steam to show the
//     change, and answering with what Steam says now;
//   - for the games Steam installed that are in Ludonimbus ("watch"), the
//     plugin reports what Steam says whenever it changes;
//   - the poll's answer carries what to tell the user in Steam (API 12,
//     `notices`): shown once each, and the next poll says which was the last;
//   - with every poll it says which games Steam runs (API 12): that is how
//     Ludonimbus knows of a game that starts without it, and of its end;
//   - collections (API 8, collections.ts): the library's collections and
//     Steam's are kept the same, every few seconds while the app answers.
// Older apps answer the poll with "not found": the plugin then polls slowly
// and does nothing else.

import { CollectionSync, canCollections } from "./collections";

type Reply = { ok: boolean; status: number; body: any };
export type Call = (method: string, path: string) => Promise<Reply>;

const POLL_MS = 2000;
/** Ludonimbus isn't running, or is too old to ask anything. */
const IDLE_POLL_MS = 15000;
/** How long Steam has to show a change. */
const CHANGE_WAIT_MS = 5000;
const VERSION = "1.0.0";
const STEAMID64_BASE = BigInt("76561197960265728");

interface Details {
  bCloudAvailable: boolean;
  bCloudEnabledForAccount: boolean;
  bCloudEnabledForApp: boolean;
  eCloudStatus?: number;
  strLaunchOptions?: string;
  /** A non-Steam shortcut: its program, and its own launch options. */
  strShortcutExe?: string;
  strShortcutLaunchOptions?: string;
}

/** A non-Steam shortcut's id: Steam gives them from here on. */
const isShortcut = (appid: number) => appid >= 0x80000000;

/** The launch options Steam has: a shortcut's are its own, which Steam also shows as the app's. */
function optionsOf(appid: number, d: Details): string | undefined {
  if (!isShortcut(appid)) return d.strLaunchOptions;
  return d.strShortcutLaunchOptions || d.strLaunchOptions || (d.strShortcutLaunchOptions ?? d.strLaunchOptions);
}

/** What a shortcut starts. */
export interface Target {
  exe: string;
  startDir: string;
  launchOptions: string;
}

const quoted = (path: string) => (path === "" || path.startsWith('"') ? path : `"${path}"`);

function point(apps: any, appid: number, to: Target) {
  apps.SetShortcutExe?.(appid, quoted(to.exe));
  apps.SetShortcutStartDir?.(appid, quoted(to.startDir));
  apps.SetAppLaunchOptions?.(appid, to.launchOptions);
}

/** Have a shortcut start something else; returns once Steam says it does (at most 3 s). */
export async function pointShortcut(appid: number, to: Target): Promise<void> {
  point(steamApps(), appid, to);
  await details(appid, (d) => !!d.strShortcutExe?.includes(to.exe), 3000);
}

interface Ask {
  id: number;
  appid: number;
  kind: "read" | "cloud" | "launchOptions" | "artwork" | "clearArtwork" | "shortcutIcon" | "shortcutName" | "addShortcut";
  on?: boolean;
  value?: string;
  /** Steam's ELibraryAssetType: 0 capsule, 1 hero, 2 logo, 3 header. */
  asset?: number;
  /** The icon file of a shortcut. */
  path?: string;
  /** A new shortcut (API 9), or a shortcut's new name (API 10). */
  name?: string;
  exe?: string;
  startDir?: string;
  launchOptions?: string;
}

const ART_KINDS = ["artwork", "clearArtwork", "shortcutIcon", "shortcutName"];

type Unregister = { unregister: () => void };

function steamApps(): any {
  return (window as any).SteamClient?.Apps;
}

const ACCOUNT_MAX = BigInt(0xffffffff);

/**
 * A Steam account id (the `userdata` folder name) from an account id or the
 * SteamID64 of one; "" for anything else, and for 0 (nobody: Steam's page
 * says that while it isn't ready).
 */
function accountOf(v: unknown): string {
  try {
    if ((typeof v !== "string" && typeof v !== "number") || v === "") return "";
    let n = BigInt(typeof v === "number" ? Math.trunc(v) : v.trim());
    if (n > ACCOUNT_MAX) n -= STEAMID64_BASE;
    return n > BigInt(0) && n <= ACCOUNT_MAX ? n.toString() : "";
  } catch {
    return "";
  }
}

/**
 * Steam account id (the `userdata` folder name) of the signed-in user, read
 * anew: "" while unknown, never a wrong one. Steam's client's own answer
 * first (at most 2 s), then the copy Steam's page keeps (`App.m_CurrentUser`).
 */
export async function currentAccount(): Promise<string> {
  try {
    const chat = (window as any).SteamClient?.WebChat;
    if (typeof chat?.GetCurrentUserAccountID === "function") {
      const id = await Promise.race([
        Promise.resolve(chat.GetCurrentUserAccountID()),
        new Promise((_, fail) => setTimeout(() => fail(new Error("timeout")), 2000)),
      ]);
      const account = accountOf(id);
      if (account) return account;
    }
  } catch {
    /* the page's copy, then */
  }
  return accountOf((window as any).App?.m_CurrentUser?.strSteamID);
}

/** What this Steam lets the plugin do. */
function capabilities(): string[] {
  const a = steamApps();
  const out: string[] = [];
  if (a?.RegisterForAppDetails) {
    if (typeof a.ToggleAppSteamCloudEnabled === "function") out.push("cloud");
    if (typeof a.SetAppLaunchOptions === "function") out.push("launchOptions");
    if (typeof a.SetCustomArtworkForApp === "function" && typeof a.ClearCustomArtworkForApp === "function") out.push("artwork");
    if (typeof a.SetShortcutIcon === "function") out.push("shortcutIcon");
    if (typeof a.AddShortcut === "function") out.push("addShortcut");
    if (typeof a.SetShortcutName === "function") out.push("shortcutName");
  }
  if (canCollections()) out.push("collections", "collectionSwitches");
  return out;
}

/** An image as Steam takes it: PNG and JPEG as they are, anything else (WebP) drawn into a PNG. */
async function forSteam(data: string, mime: string): Promise<{ data: string; ext: "png" | "jpg" }> {
  if (mime === "image/png") return { data, ext: "png" };
  if (mime === "image/jpeg") return { data, ext: "jpg" };
  const img = new Image();
  img.src = `data:${mime};base64,${data}`;
  await img.decode();
  const canvas = document.createElement("canvas");
  canvas.width = img.naturalWidth;
  canvas.height = img.naturalHeight;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("no canvas to convert the image");
  ctx.drawImage(img, 0, 0);
  return { data: canvas.toDataURL("image/png").split(",")[1] ?? "", ext: "png" };
}

/** The game's details as Steam has them now; with `until`, once it holds (at most `ms`). */
function details(appid: number, until?: (d: Details) => boolean, ms = CHANGE_WAIT_MS): Promise<Details | null> {
  return new Promise((resolve) => {
    let last: Details | null = null;
    let reg: Unregister | null = null;
    let done = false;
    const finish = (d: Details | null) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      try {
        reg?.unregister();
      } catch {
        /* gone already */
      }
      resolve(d);
    };
    const timer = setTimeout(() => finish(last), ms);
    try {
      reg = steamApps().RegisterForAppDetails(appid, (d: Details) => {
        last = d;
        if (!until || until(d)) finish(d);
      });
    } catch {
      finish(null);
    }
    if (done) {
      try {
        reg?.unregister();
      } catch {
        /* gone already */
      }
    }
  });
}

const enc = (v: string) => encodeURIComponent(v).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);

type Param = string | number | boolean | null | undefined;

function query(params: Record<string, Param>): string {
  return Object.entries(params)
    .filter(([, v]) => v !== undefined && v !== null)
    .map(([k, v]) => `${k}=${enc(typeof v === "boolean" ? (v ? "1" : "0") : String(v))}`)
    .join("&");
}

function reportOf(appid: number, d: Details): Record<string, Param> {
  const options = optionsOf(appid, d);
  return {
    available: !!d.bCloudAvailable,
    accountEnabled: !!d.bCloudEnabledForAccount,
    appEnabled: !!d.bCloudEnabledForApp,
    status: typeof d.eCloudStatus === "number" ? d.eCloudStatus : undefined,
    launchOptions: typeof options === "string" ? options : undefined,
  };
}

const signature = (appid: number, d: Details) => JSON.stringify(reportOf(appid, d));

/**
 * Set an app's launch options and wait until Steam shows them. A shortcut has
 * a setter of its own; Steam versions that don't show what it set take the
 * one for every app.
 */
async function setOptions(appid: number, want: string, before: Details): Promise<{ d: Details; ok: boolean }> {
  const apps = steamApps();
  const shows = (d: Details) => (isShortcut(appid) ? [d.strShortcutLaunchOptions ?? "", d.strLaunchOptions ?? ""].includes(want) : (d.strLaunchOptions ?? "") === want);
  const setters: Array<(appid: number, options: string) => void> = [];
  if (isShortcut(appid) && typeof apps.SetShortcutLaunchOptions === "function") setters.push((a, o) => apps.SetShortcutLaunchOptions(a, o));
  if (typeof apps.SetAppLaunchOptions === "function") setters.push((a, o) => apps.SetAppLaunchOptions(a, o));
  let d = before;
  for (const set of setters) {
    set(appid, want);
    d = (await details(appid, shows, setters.length > 1 ? CHANGE_WAIT_MS / 2 : CHANGE_WAIT_MS)) ?? d;
    if (shows(d)) return { d, ok: true };
  }
  return { d, ok: false };
}

const randomId = () => Array.from(crypto.getRandomValues(new Uint8Array(12)), (b) => b.toString(16).padStart(2, "0")).join("");

/**
 * Wait for `p` at most `ms`: a promise Steam never settles (setting artwork
 * of some shortcuts) must not stall the poll loop, and the app hears which
 * step it was.
 */
function within<T>(p: Promise<T> | T, ms: number, what: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = window.setTimeout(() => reject(new Error(`${what}: no answer in ${ms / 1000} s`)), ms);
    Promise.resolve(p).then(
      (v) => {
        window.clearTimeout(timer);
        resolve(v);
      },
      (e) => {
        window.clearTimeout(timer);
        reject(e);
      },
    );
  });
}

/** What the user is told in Steam (API 12). */
export interface Notice {
  seq: number;
  kind: "conflict" | "notUploaded" | "newer" | "store" | "other";
  key: string;
  title: string;
  text: string;
}

export class SteamHands {
  private readonly session = randomId();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private flushTimer: ReturnType<typeof setTimeout> | undefined;
  private running = false;
  /** A poll is under way; `soon`: the next one follows at the usual pace whatever comes of it. */
  private polling = false;
  private soon = false;
  private account = "";
  private readonly watching = new Map<number, Unregister>();
  private readonly latest = new Map<number, Details>();
  private readonly sent = new Map<number, string>();
  private readonly collections = new CollectionSync();
  /** The app answered the last poll: it understands API 5. */
  connected = false;
  /** The last notice shown (API 12). */
  private noticed = 0;

  /** `runs`: the games Steam runs now; `null` when this Steam doesn't say. `tell` shows a notice. */
  constructor(
    private readonly call: Call,
    private readonly runs: () => number[] | null = () => null,
    private readonly tell: (n: Notice) => void = () => undefined,
  ) {}

  start(): void {
    if (this.running || capabilities().length === 0) return;
    this.running = true;
    void this.tick();
  }

  stop(): void {
    this.running = false;
    clearTimeout(this.timer);
    clearTimeout(this.flushTimer);
    this.unwatchAll();
  }

  /** Ludonimbus was just started: ask it now, not when it is next looked for. */
  wake(): void {
    if (!this.running) return;
    this.soon = true;
    if (this.polling) return;
    clearTimeout(this.timer);
    void this.tick();
  }

  private unwatchAll(): void {
    for (const reg of this.watching.values()) {
      try {
        reg.unregister();
      } catch {
        /* gone already */
      }
    }
    this.watching.clear();
    this.latest.clear();
    this.sent.clear();
  }

  private async tick(): Promise<void> {
    let next = POLL_MS;
    this.polling = true;
    try {
      // Read anew every poll: "" (unknown) rather than a wrong one, and the app
      // then goes by the account Steam itself says is signed in.
      const account = await currentAccount();
      if (account !== this.account) {
        this.account = account;
        this.unwatchAll();
      }
      // `cs`: how the sync of the collections stands, for the app's log.
      const q = query({ session: this.session, kind: "decky", version: VERSION, caps: capabilities().join(","), account, cs: this.collections.state || undefined, run: this.runs()?.join(","), notice: this.noticed });
      const r = await this.call("GET", `/v1/steam/plugin/poll?${q}`);
      if (!r.ok) {
        this.connected = false;
        this.sent.clear();
        next = IDLE_POLL_MS;
      } else {
        this.connected = true;
        if (r.body?.resend) this.sent.clear();
        this.watch(r.body?.watch ?? []);
        for (const n of (r.body?.notices ?? []) as Notice[]) {
          if (n.seq <= this.noticed) continue;
          this.noticed = n.seq;
          this.tell(n);
        }
        for (const ask of (r.body?.requests ?? []) as Ask[]) await this.handle(ask);
        await this.flush();
        // In the background: Steam saving a collection must not hold up the poll.
        this.collections.tick(account, this.session, async (q) => {
          const c = await this.call("POST", `/v1/steam/plugin/collections?${q}`);
          return c.ok ? c.body : { error: c.body?.error ?? c.status };
        });
      }
    } catch {
      this.connected = false;
      this.sent.clear();
      next = IDLE_POLL_MS;
    }
    this.polling = false;
    if (this.soon) next = POLL_MS;
    this.soon = false;
    if (this.running) this.timer = setTimeout(() => void this.tick(), next);
  }

  private watch(appids: number[]): void {
    const want = new Set(appids.map(Number).filter((n) => Number.isFinite(n) && n > 0));
    for (const [appid, reg] of this.watching) {
      if (want.has(appid)) continue;
      try {
        reg.unregister();
      } catch {
        /* gone already */
      }
      this.watching.delete(appid);
      this.latest.delete(appid);
      this.sent.delete(appid);
    }
    for (const appid of want) {
      if (this.watching.has(appid)) continue;
      try {
        const reg = steamApps().RegisterForAppDetails(appid, (d: Details) => {
          this.latest.set(appid, d);
          clearTimeout(this.flushTimer);
          this.flushTimer = setTimeout(() => void this.flush(), 300);
        });
        this.watching.set(appid, reg);
      } catch {
        /* Steam has no details of it */
      }
    }
  }

  private async flush(): Promise<void> {
    if (!this.connected) return;
    for (const [appid, d] of this.latest) {
      const sig = signature(appid, d);
      if (this.sent.get(appid) === sig) continue;
      const r = await this.call("POST", `/v1/steam/apps/${appid}/report?${query({ session: this.session, account: this.account, ...reportOf(appid, d) })}`);
      if (r.ok) this.sent.set(appid, sig);
    }
  }

  /** Artwork (API 7): Steam sets it and writes its own files; the answer has no report. */
  private async handleArt(ask: Ask): Promise<void> {
    const appid = Number(ask.appid);
    let ok = false;
    let error = "";
    try {
      const apps = steamApps();
      if (ask.kind === "artwork") {
        const r = await within(this.call("GET", `/v1/steam/plugin/art/${ask.id}?${query({ session: this.session })}`), 4000, "image");
        if (!r.ok) throw new Error(`no image (${String(r.body?.error ?? r.status)})`);
        const img = await within(forSteam(String(r.body?.data ?? ""), String(r.body?.mime ?? "")), 3000, "image conversion");
        await within(apps.SetCustomArtworkForApp(appid, img.data, img.ext, Number(ask.asset)), 5000, "SetCustomArtworkForApp");
      } else if (ask.kind === "clearArtwork") {
        await within(apps.ClearCustomArtworkForApp(appid, Number(ask.asset)), 5000, "ClearCustomArtworkForApp");
      } else if (ask.kind === "shortcutName") {
        // A game renamed in Ludonimbus (API 10): the shortcut keeps its appid.
        apps.SetShortcutName(appid, ask.name ?? "");
      } else {
        apps.SetShortcutIcon(appid, ask.path ?? "");
      }
      ok = true;
    } catch (e) {
      error = String(e instanceof Error ? e.message : e).slice(0, 300);
    }
    await this.call("POST", `/v1/steam/plugin/done/${ask.id}?${query({ session: this.session, ok, error: error || undefined })}`);
  }

  /**
   * A new shortcut (API 9): Steam gives it its appid, which is the answer.
   * What `AddShortcut` takes from its arguments differs between Steam
   * versions, so each part is set again afterwards.
   */
  private async handleAdd(ask: Ask): Promise<void> {
    let ok = false;
    let error = "";
    let appid = 0;
    try {
      const apps = steamApps();
      const name = ask.name ?? "";
      const exe = ask.exe ?? "";
      const dir = ask.startDir ?? "";
      const options = ask.launchOptions ?? "";
      appid = Number(await within(Promise.resolve(apps.AddShortcut(name, exe, dir, options)), 8000, "AddShortcut"));
      if (!appid) throw new Error("Steam gave the shortcut no appid");
      apps.SetShortcutName?.(appid, name);
      point(apps, appid, { exe, startDir: dir, launchOptions: options });
      ok = true;
    } catch (e) {
      error = String(e instanceof Error ? e.message : e).slice(0, 300);
    }
    await this.call("POST", `/v1/steam/plugin/done/${ask.id}?${query({ session: this.session, ok, error: error || undefined, appid: appid || undefined })}`);
  }

  private async handle(ask: Ask): Promise<void> {
    if (ART_KINDS.includes(ask.kind)) return this.handleArt(ask);
    if (ask.kind === "addShortcut") return this.handleAdd(ask);
    const appid = Number(ask.appid);
    let d = await details(appid);
    let ok = false;
    let error = "";
    try {
      if (!d) throw new Error("Steam has no details of this game");
      if (ask.kind === "read") {
        ok = true;
      } else if (ask.kind === "cloud") {
        const want = !!ask.on;
        if (!d.bCloudAvailable || !!d.bCloudEnabledForApp === want) {
          ok = true;
        } else {
          steamApps().ToggleAppSteamCloudEnabled(appid);
          d = (await details(appid, (x) => !!x.bCloudEnabledForApp === want)) ?? d;
          ok = !!d.bCloudEnabledForApp === want;
          if (!ok) error = "Steam Cloud switch did not change";
        }
      } else if (ask.kind === "launchOptions") {
        const want = ask.value ?? "";
        if ((optionsOf(appid, d) ?? "") === want) {
          ok = true;
        } else {
          const set = await setOptions(appid, want, d);
          d = set.d;
          ok = set.ok;
          if (!ok) error = "launch options did not change";
          // What was set is what Steam starts it with, whichever of the two shows it.
          else if (isShortcut(appid)) d = { ...d, strShortcutLaunchOptions: want, strLaunchOptions: want };
        }
      } else {
        error = `unknown request ${String(ask.kind)}`;
      }
    } catch (e) {
      ok = false;
      error = String(e instanceof Error ? e.message : e).slice(0, 300);
    }
    if (d && this.watching.has(appid)) {
      this.latest.set(appid, d);
      this.sent.set(appid, signature(appid, d));
    }
    await this.call("POST", `/v1/steam/plugin/done/${ask.id}?${query({ session: this.session, ok, error: error || undefined, ...(d ? reportOf(appid, d) : {}) })}`);
  }
}
