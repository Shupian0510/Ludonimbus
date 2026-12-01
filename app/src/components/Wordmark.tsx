// Ludonimbus's name in the logo's pixel letters (scripts/brand-assets.mjs,
// the same 5 × 7 font as Ludonimbus's Steam images): light letters with the
// deep blue shadow beside them, as the design has it. `cell`: CSS pixels a
// cell (2 in the sidebar, 3 on the big screen), so the letters stay crisp.
import { WORDMARK } from "../brand/wordmark";

export function Wordmark({ cell = 2, className }: { cell?: number; className?: string }) {
  // The shadow sits a third of a cell down and right (a whole pixel at least), as on Steam's images.
  const off = Math.max(1, Math.round(cell / 3)) / cell;
  const w = WORDMARK.width + off;
  const h = WORDMARK.height + off;
  return (
    <svg
      className={`wordmark${className ? ` ${className}` : ""}`}
      width={Math.round(w * cell)}
      height={Math.round(h * cell)}
      viewBox={`0 0 ${w} ${h}`}
      role="img"
      aria-label="Ludonimbus"
      shapeRendering="crispEdges"
    >
      <path d={WORDMARK.path} transform={`translate(${off} ${off})`} fill="#0b2f4e" />
      <path d={WORDMARK.path} fill="#e0f2fe" />
    </svg>
  );
}
