import { type RefObject, useLayoutEffect, useRef } from "react";

/**
 * Things slide from where they were to where they are when their order
 * changes (FLIP: their places are measured after each render, relative to
 * the container so scrolling doesn't count). `selector` picks them in the
 * container; each says which one it is in `data-key`. Transform only; none
 * when the user asks for less motion.
 */
export function useFlip(ref: RefObject<HTMLElement>, selector: string) {
  const last = useRef(new Map<string, { x: number; y: number }>());
  useLayoutEffect(() => {
    const root = ref.current;
    if (!root) return;
    const base = root.getBoundingClientRect();
    const now = new Map<string, { x: number; y: number }>();
    const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    root.querySelectorAll<HTMLElement>(selector).forEach((el) => {
      const r = el.getBoundingClientRect();
      const p = { x: r.left - base.left, y: r.top - base.top };
      now.set(el.dataset.key!, p);
      const before = last.current.get(el.dataset.key!);
      if (!before || reduce || !el.animate) return;
      const dx = before.x - p.x;
      const dy = before.y - p.y;
      // Only a move between places, not the container growing or a scroll.
      if (Math.abs(dx) < 2 && Math.abs(dy) < 2) return;
      el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "translate(0, 0)" }], { duration: 260, easing: "cubic-bezier(0.22, 1, 0.36, 1)" });
    });
    last.current = now;
  });
}
