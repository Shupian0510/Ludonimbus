// How far the cloud's games being brought here are, from the step the backend
// told of each (importRun.ts keeps them): which ended, and how much of the way
// is behind. Apart from the store, so that it runs without the window. Tests:
// ../test_import_share.mjs.
import type { ImportStep } from "./api";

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

/**
 * How far some games are together: the ones that ended, whatever came of it
 * (a failed one and one to compare too, not only the ones taken), and the
 * share of all of it (0–1).
 */
export function importShare(rows: { step: ImportStep }[]): { done: number; share: number } {
  const sum = rows.reduce((n, r) => n + shareOf(r.step), 0);
  return { done: rows.filter((r) => isEnd(r.step)).length, share: rows.length ? sum / rows.length : 0 };
}
