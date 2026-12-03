// How the work in `activity.ts` shows (docs/ui-design.md, section 4.4): a
// coloured bar along the top of the window, and one line in the sidebar that
// says what it is. Both are decoration over real state: they appear with the
// first activity and leave with the last.
import { useEffect, useRef, useState } from "react";
import { type Activity, progressOf, useActivities } from "../activity";
import { useT } from "../i18n";

/** The bar stays a moment after the work ends, full, then fades. */
const DONE_MS = 520;

/**
 * The coloured bar at the top of the window. With a count it fills as the
 * work goes; without one the colours flow. Only `transform` and `opacity`
 * move, and nothing moves while the window is hidden (theme.css).
 */
export function ActivityBar() {
  const t = useT();
  const list = useActivities();
  const busy = list.length > 0;
  const share = progressOf(list);
  const [leaving, setLeaving] = useState(false);
  const was = useRef(false);
  useEffect(() => {
    if (busy) {
      was.current = true;
      setLeaving(false);
      return;
    }
    if (!was.current) return;
    was.current = false;
    setLeaving(true);
    const id = setTimeout(() => setLeaving(false), DONE_MS);
    return () => clearTimeout(id);
  }, [busy]);
  if (!busy && !leaving) return null;
  const named = list.find((a) => !a.quiet) ?? list[0];
  const fill = leaving ? 1 : share == null ? 1 : Math.max(0.04, share);
  return (
    <div
      className={`activity-bar${leaving ? " done" : ""}${!leaving && share == null ? " flow" : ""}`}
      role="progressbar"
      aria-label={named?.label ?? t.hub.activity.working}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={share == null ? undefined : Math.round(share * 100)}
    >
      <i style={{ transform: `scaleX(${fill})` }}>
        <b />
      </i>
    </div>
  );
}

/** What is being done, in the sidebar: a drop of colour, the word, how far, and on which game. */
export function ActivityLine({ mini }: { mini?: boolean }) {
  const t = useT();
  const list = useActivities().filter((a) => !a.quiet);
  if (list.length === 0) return null;
  const a: Activity = list[list.length - 1];
  const count = a.total != null && a.total > 1 ? t.hub.activity.of(Math.min(a.done + 1, a.total), a.total) : "";
  const text = [a.label, count].filter(Boolean).join(" ");
  // The drop fills as the work goes; half full when there is nothing to count.
  const level = a.total != null && a.total > 0 ? Math.min(1, (a.part ?? a.done) / a.total) : 0.5;
  return (
    <div className="activity-line" role="status" title={mini ? [text, a.detail].filter(Boolean).join(" · ") : a.detail}>
      <span className="activity-orb" aria-hidden>
        <i style={{ transform: `translateY(${Math.round((0.86 - level * 0.72) * 100)}%)` }}>
          <b />
        </i>
      </span>
      <span className="nav-label">
        <b>{text}</b>
        {a.detail && <span className="muted">{a.detail}</span>}
      </span>
    </div>
  );
}
