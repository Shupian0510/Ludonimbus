// The big screen's frame, as RecompLauncher's TV mode lays it out: the bar at
// the top (the sections LB / RB go through, or a Back pill on a game's
// pages; the cloud and the time on the right), the page in between, the
// hints at the bottom. Behind it, the art of the game in view.
import { useEffect, useState } from "react";
import type { Overview } from "../api";
import type { ArtView } from "../bindings/ArtView";
import { currentLang, useT } from "../i18n";
import { useWindowVisible } from "../useWindowVisible";
import { Glyph } from "./nav";

/** The big screen's sections, in the bar: LB / RB go through them. */
export type Section = "library" | "convert" | "media" | "add" | "settings";
export const SECTIONS: Section[] = ["library", "convert", "media", "add", "settings"];

function Clock() {
  const visible = useWindowVisible();
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    if (!visible) return;
    setNow(new Date());
    const id = setInterval(() => setNow(new Date()), 20_000);
    return () => clearInterval(id);
  }, [visible]);
  return <span className="hh-clock">{now.toLocaleTimeString(currentLang(), { hour: "2-digit", minute: "2-digit" })}</span>;
}

/**
 * `section`: the section shown (its tabs in the middle); else `back` (what B
 * goes back to) or `title` (a page of its own: the guide, the cloud).
 */
export function Bar({ section, back, title, overview }: { section?: Section; back?: string; title?: string; overview: Overview | null }) {
  const t = useT();
  const h = t.handheld;
  return (
    <header className="hh-topbar">
      <span className="hh-brand">
        <img src="/app-icon-small.svg" alt="" />
        <span>Ludonimbus</span>
      </span>
      {section ? (
        <nav className="hh-sections" aria-label={h.sectionsLabel}>
          <Glyph b="lb" />
          {SECTIONS.map((s) => (
            <span key={s} className={s === section ? "on" : ""} aria-current={s === section ? "page" : undefined}>
              {h.sections[s]}
            </span>
          ))}
          <Glyph b="rb" />
        </nav>
      ) : back ? (
        <span className="hh-backpill">
          <Glyph b="b" />
          <span>{back}</span>
        </span>
      ) : (
        <span className="hh-bar-title">{title}</span>
      )}
      <span className="hh-status">
        {overview && <span className="hh-status-cloud">{overview.cloud.kind === "none" ? h.noCloud : overview.cloud.label}</span>}
        <Clock />
      </span>
    </header>
  );
}

/** The art behind the page (a game's background, else its cover), shaded so the words stay readable. */
export function Backdrop({ art }: { art?: ArtView | null }) {
  const src = art?.hero ?? art?.wide ?? art?.cover ?? null;
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <div className={`hh-backdrop${src && failed !== src ? "" : " plain"}${!art?.hero && !art?.wide && art?.cover ? " soft" : ""}`} aria-hidden>
      {src && failed !== src && <img key={src} src={src} alt="" onError={() => setFailed(src)} />}
    </div>
  );
}
