// The saves tab's branch tree (「分支树」): a game's saves as the history
// they are, each drawn under the save it was played on from (its `parent`).
// Going back to an older save and playing on, or two devices playing on
// from the same save, starts a branch; a save kept before a restore
// replaced it is a short dashed one. Lanes as in `git log --graph`: newest
// first, each lane waits for the save its last one came from.
import type { SnapshotSummary } from "../api";
import { useT } from "../i18n";

/** One row of the tree: the save, its lane, and the lines through the row. */
export interface TreeRow {
  s: SnapshotSummary;
  /** The lane its dot is in. */
  col: number;
  /** A newer save came from it in the same lane: a line from the top to the dot. */
  above: boolean;
  /** It came from a save further down: a line from the dot to the bottom. */
  below: boolean;
  /** Lanes of other newer saves that came from it: they end here, curving into the dot (a branch starts here). */
  joins: number[];
  /** Lanes that only pass by this row. */
  through: number[];
  /** It came from a save the list doesn't have any more (cleaned up by the keep rules). */
  earlier: boolean;
}

/**
 * Lay the saves out as a tree, newest first. A lane is free again once the
 * branch in it reached the save it came from, and the next branch takes the
 * leftmost free lane. Returns the rows and how many lanes are used.
 */
export function layoutTree(list: SnapshotSummary[]): { rows: TreeRow[]; lanes: number } {
  const order = [...list].sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt) || (a.id < b.id ? 1 : -1));
  const ids = new Set(order.map((s) => s.id));
  const placed = new Set<string>();
  // What each lane waits for: the id of the save its last one came from; null: free.
  const waits: (string | null)[] = [];
  const rows: TreeRow[] = [];
  let lanes = 0;
  for (const s of order) {
    const mine = waits.flatMap((id, c) => (id === s.id ? [c] : []));
    let col = mine[0] ?? waits.indexOf(null);
    if (col < 0) col = waits.length;
    const through = waits.flatMap((id, c) => (id !== null && id !== s.id ? [c] : []));
    for (const c of mine.slice(1)) waits[c] = null;
    placed.add(s.id);
    // A parent already above (clocks of two devices disagreeing) is not drawn to.
    const parent = s.parent && ids.has(s.parent) && !placed.has(s.parent) ? s.parent : null;
    waits[col] = parent;
    rows.push({ s, col, above: mine.length > 0, below: !!parent, joins: mine.slice(1), through, earlier: !!s.parent && !ids.has(s.parent) });
    lanes = Math.max(lanes, col + 1, ...through.map((c) => c + 1), ...mine.map((c) => c + 1));
    while (waits.length && waits[waits.length - 1] === null) waits.pop();
  }
  return { rows, lanes };
}

/** How far apart lanes are, and where a row's dot is from the top of its cell (the middle of the save's first line, 44px high: organize.css). */
export const LANE_W = 14;
export const NODE_Y = 26;
/** Lane colours: tokens in organize.css (`.lane-0` …). */
const LANE_COLORS = 5;
const x = (col: number) => 8 + col * LANE_W;
const lane = (col: number) => `lane-${col % LANE_COLORS}`;

/**
 * The lines and the dot of one row, beside the save's row. `kind` says how
 * the dot looks: the save this device is at, a backup, kept beside the
 * history (before a restore replaced it), or any other.
 */
export function TreeCell({ row, lanes, kind, forks }: { row: TreeRow; lanes: number; kind: "current" | "kept" | "side" | "plain"; forks: number }) {
  const t = useT();
  const width = x(lanes - 1) + 8;
  return (
    <div className="tree-cell" style={{ width }} aria-hidden>
      {row.through.map((c) => (
        <i key={`t${c}`} className={`tl v ${lane(c)}`} style={{ left: x(c) }} />
      ))}
      {row.above && <i className={`tl up ${lane(row.col)}`} style={{ left: x(row.col) }} />}
      {row.below && <i className={`tl down ${lane(row.col)}`} style={{ left: x(row.col) }} />}
      {row.earlier && <i className={`tl tail ${lane(row.col)}`} style={{ left: x(row.col) }} title={t.saves.treeEarlier} />}
      {row.joins.length > 0 && (
        <svg className="tree-joins" width={width} height={NODE_Y}>
          {row.joins.map((c) => (
            <path key={c} className={lane(c)} d={`M${x(c)} 0 C${x(c)} ${NODE_Y * 0.6} ${x(row.col)} ${NODE_Y * 0.35} ${x(row.col)} ${NODE_Y}`} />
          ))}
        </svg>
      )}
      <span className={`tree-node ${lane(row.col)} ${kind}`} style={{ left: x(row.col) }} title={forks > 1 ? t.saves.treeFork(forks) : undefined} />
    </div>
  );
}
