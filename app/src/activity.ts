// What Ludonimbus is working on right now (docs/ui-design.md, section 4.4):
// uploads, syncs, restores, checks. One store for the whole window, shown as
// the coloured bar at the top, a line in the sidebar and a line under the
// cover of each game it touches. Nothing here does the work: whoever does
// it says so with `withActivity`, and says how far it got.
import { useSyncExternalStore } from "react";

export interface Activity {
  id: number;
  /** What it is, in a word or two ("正在上传"). */
  label: string;
  /** What it is on now: a game's name. */
  detail?: string;
  /** Steps done, and in all. No total: how far isn't known, the bar flows. */
  done: number;
  total: number | null;
  /** How far in steps, with the parts of the ones under way (2.4 of 10): what the bar fills by. Not known: the steps done. */
  part: number | null;
  /** The games it touches now: their cards show the line too. */
  keys: string[];
  /** Background work (checking the library): the bar only, no words. */
  quiet: boolean;
}

export interface ActivityHandle {
  /** `done` of the total are through; it is on `detail` (of the games `keys`) now, `part` with what of it is done. */
  step: (done: number, detail?: string, keys?: string[], part?: number) => void;
  end: () => void;
}

let list: Activity[] = [];
let seq = 0;
const listeners = new Set<() => void>();

function publish(next: Activity[]) {
  list = next;
  for (const l of listeners) l();
}

export function startActivity(label: string, opts: { total?: number; detail?: string; keys?: string[]; quiet?: boolean } = {}): ActivityHandle {
  const id = ++seq;
  publish([...list, { id, label, detail: opts.detail, done: 0, total: opts.total ?? null, part: null, keys: opts.keys ?? [], quiet: !!opts.quiet }]);
  return {
    step: (done, detail, keys, part) => publish(list.map((a) => (a.id === id ? { ...a, done, part: part ?? null, detail: detail ?? a.detail, keys: keys ?? a.keys } : a))),
    end: () => publish(list.filter((a) => a.id !== id)),
  };
}

/** Run `work` as an activity: it ends when the work does, whatever came of it. */
export async function withActivity<T>(
  label: string,
  opts: { total?: number; detail?: string; keys?: string[]; quiet?: boolean },
  work: (a: ActivityHandle) => Promise<T>,
): Promise<T> {
  const a = startActivity(label, opts);
  try {
    return await work(a);
  } finally {
    a.end();
  }
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

export function useActivities(): Activity[] {
  return useSyncExternalStore(
    subscribe,
    () => list,
    () => list,
  );
}

/** The games something is being done to right now. */
export function busyKeys(activities: Activity[]): Set<string> {
  return new Set(activities.flatMap((a) => a.keys));
}

/** How far all of it has got (0–1); null when none of it can say. */
export function progressOf(activities: Activity[]): number | null {
  const counted = activities.filter((a) => a.total != null && a.total > 0);
  if (counted.length === 0) return null;
  const total = counted.reduce((n, a) => n + a.total!, 0);
  const done = counted.reduce((n, a) => n + Math.min(a.part ?? a.done, a.total!), 0);
  return total > 0 ? done / total : null;
}
