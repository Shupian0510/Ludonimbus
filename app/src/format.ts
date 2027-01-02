import type { Health, Outcome, PlaytimeSummary, Skip, Status, StatusReport, Trigger } from "./api";
import { msg } from "./i18n";

export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

export function relTime(iso: string | null | undefined): string {
  const f = msg().format;
  if (!iso) return f.never;
  const t = new Date(iso).getTime();
  const diff = (Date.now() - t) / 1000;
  if (diff < 45) return f.justNow;
  if (diff < 3600) return f.minutesAgo(Math.round(diff / 60));
  if (diff < 86400) return f.hoursAgo(Math.round(diff / 3600));
  if (diff < 86400 * 30) return f.daysAgo(Math.round(diff / 86400));
  return dateTime(iso);
}

/** Playtime: minutes below an hour, then hours with one decimal. */
export function duration(secs: number): string {
  const f = msg().format;
  if (secs < 3600) return f.minutes(Math.max(1, Math.round(secs / 60)));
  const h = secs / 3600;
  return f.hours(h >= 100 ? String(Math.round(h)) : h.toFixed(1));
}

/**
 * Where a game's playtime comes from, `[name, seconds]`, adding up to the
 * total: each platform's own count (Steam, Ryujinx…) and what Ludonimbus
 * recorded where nothing counts. Empty when it is only what Ludonimbus recorded.
 */
export function playtimeSources(p: PlaytimeSummary): Array<[string, number]> {
  const list = (p.sources ?? []).filter((x) => x.secs > 0);
  if (list.length === 0 || (list.length === 1 && list[0].source === "ludonimbus")) return [];
  return list.map((x) => [x.source === "ludonimbus" ? msg().game.playtimeTracked : x.name, x.secs]);
}

/** Shown when hovering a game's playtime: where it comes from, then each device. */
export function playtimeTip(p: PlaytimeSummary): string {
  const g = msg().game;
  const lines = [g.playtimeTitle];
  const sources = playtimeSources(p);
  for (const [name, secs] of sources) lines.push(g.playtimeSource(name, duration(secs)));
  if (sources.length > 0 && p.devices.length > 0) lines.push("", g.playtimeDevices);
  for (const d of p.devices) lines.push(g.playtimeDevice(d.deviceName, duration(d.secs), d.thisDevice));
  return lines.join("\n");
}

export function dateTime(iso: string | number): string {
  const d = typeof iso === "number" ? new Date(iso * 1000) : new Date(iso);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

export function triggerLabel(t: Trigger): string {
  return msg().format.trigger[t] ?? t;
}

const statusTone: Record<Status, "ok" | "info" | "warn" | "bad" | "muted"> = {
  synced: "ok",
  localChanged: "info",
  cloudNewer: "info",
  canRestore: "info",
  savesMissing: "warn",
  notUploaded: "info",
  conflict: "warn",
  offline: "muted",
  noCloud: "muted",
  empty: "muted",
  error: "bad",
};

/** The icon beside a status's word (the one map of them, kit.tsx's `statusVisual` too): a tick for synced, an arrow for saves on their way up or down. */
const statusIcons: Record<Status, string> = {
  synced: "check",
  localChanged: "upload",
  notUploaded: "upload",
  cloudNewer: "download",
  canRestore: "download",
  savesMissing: "warn",
  conflict: "warn",
  offline: "cloud",
  noCloud: "cloud",
  empty: "file",
  error: "warn",
};

/** `localFiles`: how many save files are here (`StatusReport.localFiles`): with some, not all saves are missing. */
export function statusInfo(s: Status, localFiles = 0): { label: string; tone: "ok" | "info" | "warn" | "bad" | "muted"; icon: string } {
  const f = msg().format;
  return { label: s === "savesMissing" && localFiles > 0 ? f.someMissing : f.status[s], tone: statusTone[s], icon: statusIcons[s] };
}

/**
 * What a game that waits for a choice between saves says of them, by what is
 * known: `title`; `why` they differ, unless the title says it or what is said of
 * another device's saves does (`olderApp`); and all of it for the `?`. Without
 * saves here only the cloud's can be chosen. The one place for the page, the big
 * screen and the lists.
 */
export function conflictWords(check: Pick<StatusReport, "localFiles" | "olderApp" | "whoChanged"> | null): { title: string; why: string; hint: string } {
  const { conflictTitle, conflictHint, apart, unsure, choose } = msg().game;
  const says = (title: string, why: string) => ({ title, why, hint: choose(why) });
  if (check?.localFiles === 0) return says(apart.title, apart.noneWhy);
  if (check?.olderApp) return says(unsure.title, "");
  switch (check?.whoChanged) {
    case "both":
      return { title: conflictTitle, why: "", hint: conflictHint };
    case "cloud":
      return says(apart.title, apart.why);
    case "anew":
      return says(unsure.title, unsure.anew);
    default:
      return says(unsure.title, unsure.why);
  }
}

export function outcomeText(o: Outcome, name?: string): string {
  const f = msg().format.outcome;
  switch (o.kind) {
    case "upToDate":
      return f.upToDate(name);
    case "uploaded":
      return f.uploaded(name);
    case "queued":
      return f.queued(name);
    case "pulled":
      return f.pulled(name, o.device);
    case "conflict":
      return { both: f.conflict, cloud: f.apart, anew: f.unsure, unknown: f.unsure }[o.whoChanged](name);
    case "nothingToSave":
      return f.nothingToSave(name);
    case "noCloud":
      return f.noCloud;
    case "offline":
      return f.offline(o.message);
    case "skipped":
      // Not about a newer version: what is missing here stays missing.
      return o.why.kind === "savesMissing" ? f.missing(name) : f.skipped(name, skipText(o.why));
    case "changed":
      return f.changed(name);
  }
}

/** Why a sync left a newer version in the cloud (`Outcome` "skipped"). */
function skipText(why: Exclude<Skip, { kind: "savesMissing" }>): string {
  const s = msg().format.skip;
  switch (why.kind) {
    case "steamCloud":
      return s.steamCloud;
    case "xboxContainers":
      return s.xboxContainers;
    case "tooNew":
      return s.tooNew(why.version || "?");
    case "notByItself":
      return s.notByItself;
  }
}

export function healthText(h: Health): { text: string; tone: "ok" | "warn" | "muted" | "bad"; fixable: boolean } {
  const f = msg().format.health;
  switch (h.state) {
    case "ok":
      return { text: f.ok, tone: "ok", fixable: false };
    case "disabled":
      return { text: f.disabled, tone: "muted", fixable: false };
    case "notLinked":
      return { text: f.notLinked, tone: "muted", fixable: false };
    case "noSteam":
      return { text: f.noSteam, tone: "muted", fixable: false };
    case "changed":
      return { text: f.changed(h.exe), tone: "warn", fixable: true };
    case "runnerMoved":
      return { text: f.runnerMoved, tone: "warn", fixable: true };
    case "shortcutMissing":
      return h.candidateAppid
        ? { text: f.shortcutRecreated, tone: "warn", fixable: true }
        : { text: f.shortcutMissing, tone: "bad", fixable: false };
  }
}
