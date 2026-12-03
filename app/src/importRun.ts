// Bringing games the cloud has onto this PC, and how far each one is
// (docs/ui-design.md, section 3). One store for the whole window: the list
// that started it can be closed and opened again while it goes on, and the
// grey card, the cloud game's page and the first-run guide show the same.
// The backend does the work (crates/core/src/cloudimport.rs) and tells each
// step as `import-progress`; App listens once for the window.
import { useSyncExternalStore } from "react";
import { withActivity } from "./activity";
import { api, type CloudOnlyView, errorText, type Found, type ImportProgress, type ImportStep } from "./api";
import { msg } from "./i18n";

/** A game to bring here: the one found here it is, or a program the user picked, or its saves alone. */
export interface ImportRequest {
  game: CloudOnlyView;
  found?: Found | null;
  exe?: string | null;
}

export interface ImportRow {
  /** Its key in the cloud. */
  key: string;
  name: string;
  cover: string | null;
  step: ImportStep;
  /** Its key in the library, once it was added. */
  added: string | null;
}

/** Nothing more happens to it. */
export const isEnd = (s: ImportStep) => s.kind !== "waiting" && s.kind !== "checking" && s.kind !== "downloading" && s.kind !== "applying";

/** How far one game is (0–1). */
function shareOf(s: ImportStep): number {
  switch (s.kind) {
    case "waiting":
      return 0;
    case "checking":
      return 0.1;
    case "downloading":
      return 0.2 + (s.total > 0 ? 0.7 * Math.min(1, s.done / s.total) : 0);
    case "applying":
      return 0.95;
    default:
      return 1;
  }
}

/** How far some games are together: the ones done, and the share of all of it (0–1). */
export function importShare(rows: ImportRow[]): { done: number; share: number } {
  const sum = rows.reduce((n, r) => n + shareOf(r.step), 0);
  return { done: rows.filter((r) => isEnd(r.step)).length, share: rows.length ? sum / rows.length : 0 };
}

let rows: Record<string, ImportRow> = {};
const listeners = new Set<() => void>();

function publish(next: Record<string, ImportRow>) {
  rows = next;
  for (const l of listeners) l();
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

/** Every game an import touched while the window is open, by its key in the cloud. */
export function useImportRows(): Record<string, ImportRow> {
  return useSyncExternalStore(
    subscribe,
    () => rows,
    () => rows,
  );
}

/** The games imported together last, from the library's list: they come on while it is closed, whatever page is open. */
export interface ImportBatch {
  list: ImportRequest[];
  running: boolean;
}

let batch: ImportBatch | null = null;

function setBatch(b: ImportBatch | null) {
  batch = b;
  for (const l of listeners) l();
}

export function useImportBatch(): ImportBatch | null {
  return useSyncExternalStore(
    subscribe,
    () => batch,
    () => batch,
  );
}

/** [`startImport`] as the library's list. */
export async function importBatch(list: ImportRequest[]): Promise<ImportProgress[]> {
  setBatch({ list, running: true });
  try {
    return await startImport(list);
  } finally {
    setBatch({ list, running: false });
  }
}

/** The list was seen to its end. */
export const dropBatch = () => setBatch(null);

const watching = new Set<(p: ImportProgress) => void>();

/** A step the backend told (`import-progress`). */
export function importProgress(p: ImportProgress) {
  for (const w of watching) w(p);
}

/**
 * Bring `list` here: added to the library, and the cloud's saves taken where
 * they can simply replace the ones here. Where each ended; a game that
 * couldn't be added says why, nothing is thrown.
 */
export async function startImport(list: ImportRequest[]): Promise<ImportProgress[]> {
  if (list.length === 0) return [];
  const keys = list.map((x) => x.game.key);
  const mine = new Set(keys);
  publish({
    ...rows,
    ...Object.fromEntries(list.map(({ game }) => [game.key, { key: game.key, name: game.name, cover: game.art.cover, step: { kind: "waiting" as const }, added: null }])),
  });
  return withActivity(msg().hub.activity.restoring, { total: list.length, detail: list[0].game.name, keys }, async (a) => {
    const on = (p: ImportProgress) => {
      const row = rows[p.key];
      if (!mine.has(p.key) || !row) return;
      publish({ ...rows, [p.key]: { ...row, step: p.step, added: p.added ?? row.added } });
      const own = keys.map((k) => rows[k]);
      const now = own.filter((r) => !isEnd(r.step));
      const active = now.filter((r) => r.step.kind !== "waiting");
      const { done, share } = importShare(own);
      a.step(
        done,
        active[0]?.name ?? now[0]?.name,
        now.flatMap((r) => (r.added && r.added !== r.key ? [r.key, r.added] : [r.key])),
        share * list.length,
      );
    };
    watching.add(on);
    try {
      const ends = await api.importGames(list.map((x) => ({ key: x.game.key, found: x.found ?? null, exe: x.exe ?? null })));
      // Told once more, should an event have been lost.
      for (const p of ends) on(p);
      return ends;
    } catch (e) {
      const failed = keys.filter((k) => !isEnd(rows[k].step)).map((key) => ({ key, added: rows[key].added, step: { kind: "failed" as const, message: errorText(e) } }));
      for (const p of failed) on(p);
      return keys.map((key) => ({ key, added: rows[key].added, step: rows[key].step }));
    } finally {
      watching.delete(on);
    }
  });
}
