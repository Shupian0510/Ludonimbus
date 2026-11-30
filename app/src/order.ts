// The user's own order of the library (docs/ui-design.md, section 3): each
// card has a key (`ord:<key>`, ludonimbus_core::shelf), compared as strings.
// A key between two others can always be made, so moving one game writes
// one card: fractional indexing, keys being base-62 fractions without a
// trailing "0".

const DIGITS = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/** A key strictly between `a` and `b` (`a` "" = the lowest, `b` null = above all). Neither ends in "0". */
function midpoint(a: string, b: string | null): string {
  if (b !== null) {
    // The prefix they share stays.
    let n = 0;
    while ((a[n] ?? "0") === b[n]) n++;
    if (n > 0) return b.slice(0, n) + midpoint(a.slice(n), b.slice(n));
  }
  const da = a ? DIGITS.indexOf(a[0]) : 0;
  const db = b !== null ? DIGITS.indexOf(b[0]) : DIGITS.length;
  if (db - da > 1) return DIGITS[Math.round((da + db) / 2)];
  if (b && b.length > 1) return b.slice(0, 1);
  return DIGITS[da] + midpoint(a.slice(1), null);
}

/** A key after `before` and before `after` (either missing: no bound on that side). */
export function between(before: string | null | undefined, after: string | null | undefined): string {
  return midpoint(before ?? "", after ?? null);
}

/** `n` keys in order after `before` and before `after`, for cards that have none yet. */
export function spread(n: number, before: string | null | undefined, after: string | null | undefined): string[] {
  const out: string[] = [];
  let prev = before ?? null;
  for (let i = 0; i < n; i++) {
    const k = between(prev, after);
    out.push(k);
    prev = k;
  }
  return out;
}

/** A card's place among others: its key first, cards without one after them in the order they had. */
export function byOrder<T>(list: T[], keyOf: (x: T) => string | null): T[] {
  return list
    .map((x, i) => ({ x, i, k: keyOf(x) }))
    .sort((a, b) => (a.k && b.k ? (a.k < b.k ? -1 : a.k > b.k ? 1 : a.i - b.i) : a.k ? -1 : b.k ? 1 : a.i - b.i))
    .map((e) => e.x);
}
