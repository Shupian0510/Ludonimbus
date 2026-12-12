import { type RefObject, useLayoutEffect, useRef } from "react";

/** `--dur-3` and `--ease-out` of the stylesheet: what grows or shrinks beside a thing that slides keeps pace with it. */
const PACE = { duration: 240, easing: "cubic-bezier(0.22, 1, 0.36, 1)" };

/** Where `el` is laid out in `root`, whatever moves it on the screen at the moment (a slide, a hover). */
function place(el: HTMLElement, root: HTMLElement) {
  let x = 0;
  let y = 0;
  for (let at: Element | null = el; at instanceof HTMLElement && at !== root; at = at.offsetParent) {
    x += at.offsetLeft;
    y += at.offsetTop;
    const from = at.offsetParent;
    // `root` is placed by the same one: count from `root`.
    if (from && from !== root && from.contains(root)) return { x: x - root.offsetLeft, y: y - root.offsetTop };
  }
  return { x, y };
}

/**
 * Things slide from where they were to where they are when their order
 * changes (FLIP: where they are laid out in the container is compared after
 * each render, so scrolling doesn't count, nor does a render while they
 * slide). One that is moved again on its way goes on from where it is seen.
 * `selector` picks them in the container; each says which one it is in
 * `data-key`. Transform only; none when the user asks for less motion.
 */
export function useFlip(ref: RefObject<HTMLElement>, selector: string) {
  const last = useRef(new Map<string, { x: number; y: number }>());
  const slides = useRef(new WeakMap<Element, { run: Animation; dx: number; dy: number }>());
  useLayoutEffect(() => {
    const root = ref.current;
    if (!root) return;
    const now = new Map<string, { x: number; y: number }>();
    const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    root.querySelectorAll<HTMLElement>(selector).forEach((el) => {
      // Not shown: it has no place.
      if (!el.offsetParent) return;
      const p = place(el, root);
      now.set(el.dataset.key!, p);
      const before = last.current.get(el.dataset.key!);
      if (!before || reduce || !el.animate) return;
      // Only a move between places, not the container growing.
      if (Math.abs(before.x - p.x) < 2 && Math.abs(before.y - p.y) < 2) return;
      const s = slides.current.get(el);
      const rest = s ? 1 - (s.run.effect?.getComputedTiming().progress ?? 1) : 0;
      const dx = before.x - p.x + (s?.dx ?? 0) * rest;
      const dy = before.y - p.y + (s?.dy ?? 0) * rest;
      const run = el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "translate(0, 0)" }], PACE);
      slides.current.set(el, { run, dx, dy });
    });
    last.current = now;
  });
}
