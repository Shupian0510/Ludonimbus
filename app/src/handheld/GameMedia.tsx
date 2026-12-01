// Big screen: one game's achievements and screenshots (the desktop game
// page's two tabs). LB / RB switch between them. Achievements not linked yet
// offer the trophy data found for the game, linked with A; A on a screenshot
// shows it large, where LB / RB go through the others.
import { useEffect, useRef, useState } from "react";
import { achievementsApi, type AchievementsView } from "../achievementsApi";
import { api, errorText, type Overview } from "../api";
import type { AchievementCandidate } from "../bindings/AchievementCandidate";
import type { AchievementItem } from "../bindings/AchievementItem";
import type { Shot } from "../bindings/Shot";
import { When } from "../components/kit";
import { Badge, Icon, Spinner, useUi } from "../components/ui";
import { dateTime } from "../format";
import { msg, useT } from "../i18n";
import { Backdrop } from "./Frame";
import { focusFirst, Glyph, Hints, useButtons } from "./nav";

type Tab = "achievements" | "screenshots";

export function GameMedia({ overview, gameKey, onBack }: { overview: Overview; gameKey: string; onBack: () => void }) {
  const t = useT();
  const h = t.handheld;
  const a = t.achievements;
  const ui = useUi();
  const game = overview.games.find((g) => g.key === gameKey);
  const [tab, setTab] = useState<Tab>("achievements");
  const [view, setView] = useState<AchievementsView | null>(null);
  const [failed, setFailed] = useState(false);
  const [candidates, setCandidates] = useState<AchievementCandidate[] | null>(null);
  const [fallback, setFallback] = useState<string | null | undefined>(undefined);
  const [shots, setShots] = useState<Shot[] | null>(null);
  const [big, setBig] = useState<number | null>(null);
  const [linking, setLinking] = useState(false);

  useEffect(() => {
    achievementsApi.view(gameKey).then(setView, () => setFailed(true));
  }, [gameKey]);
  // Not linked: the trophy data found for it. Achievements without an icon of their own show the game's.
  useEffect(() => {
    if (!view) return;
    if (!view.source) achievementsApi.candidates(gameKey).then(setCandidates, () => setCandidates([]));
    if (view.gameIcon) achievementsApi.gameIcon(gameKey).then(setFallback, () => setFallback(null));
    else setFallback(null);
  }, [view, gameKey]);
  useEffect(() => {
    if (tab === "screenshots" && !shots) api.screenshots(gameKey).then((g) => setShots(g.shots), () => setShots([]));
  }, [tab, shots, gameKey]);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [tab, view, candidates, shots]);

  const flip = () => setTab((x) => (x === "achievements" ? "screenshots" : "achievements"));
  useButtons({ lb: flip, rb: flip, b: onBack });

  const link = async (c: AchievementCandidate) => {
    setLinking(true);
    try {
      setView(await achievementsApi.link(gameKey, c.binding));
      ui.toast(msg().achievements.linked, "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setLinking(false);
    }
  };

  // Unlocked first, the newest at the top; then the rest in their own order.
  const items = view ? [...view.items].sort((x, y) => (y.unlockedAt ?? "").localeCompare(x.unlockedAt ?? "")) : [];
  const shown = (shots ?? []).filter((s) => s.thumbUrl || s.hasThumb || s.onThisPc || s.inCloud);

  return (
    <>
      <Backdrop art={game?.art} />
      <div className="hh-libbar">
        <Glyph b="lb" />
        <div className="hh-libtabs" role="tablist">
          <span role="tab" aria-selected={tab === "achievements"} className={tab === "achievements" ? "on" : ""}>
            {h.achievements}
          </span>
          <span role="tab" aria-selected={tab === "screenshots"} className={tab === "screenshots" ? "on" : ""}>
            {h.screenshots}
          </span>
        </div>
        <Glyph b="rb" />
      </div>
      <main className="hh-main">
        {tab === "achievements" &&
          (failed ? (
            <p className="hh-center muted">{a.empty}</p>
          ) : !view ? (
            <div className="hh-center">
              <Spinner />
            </div>
          ) : !view.source ? (
            <section className="hh-ach-none">
              <h2>{a.noSource}</h2>
              <p className="muted">{a.noSourceHint}</p>
              {candidates === null && <Spinner />}
              {candidates && candidates.length > 0 && (
                <>
                  <h3>{a.found}</h3>
                  <div className="hh-list">
                    {candidates.map((c) => (
                      <button key={`${c.binding.source}:${c.binding.sourceId}:${c.location}`} data-nav className="hh-list-row" disabled={linking} onClick={() => void link(c)}>
                        <Icon name="trophy" size={22} />
                        <span className="hh-grow">
                          {c.title ?? c.binding.sourceId} <Badge tone="muted">{c.binding.source}</Badge>
                        </span>
                        <span className="muted">{a.link}</span>
                      </button>
                    ))}
                  </div>
                </>
              )}
              {candidates && candidates.length === 0 && <p className="muted">{h.achLinkDesktop}</p>}
            </section>
          ) : (
            <>
              <div className="hh-ach-head">
                <span className="hh-ach-count">
                  {view.unlocked} / {view.total}
                </span>
                <span className="hh-bar" aria-hidden>
                  <span style={{ width: `${view.total ? Math.round((view.unlocked / view.total) * 100) : 0}%` }} />
                </span>
                {view.sourceLabel && <span className="muted">{view.sourceLabel}</span>}
              </div>
              {items.length === 0 && <p className="muted">{a.empty}</p>}
              <div className="hh-list">
                {items.map((it) => (
                  <AchRow key={it.id} gameKey={gameKey} item={it} fallback={fallback} />
                ))}
              </div>
            </>
          ))}
        {tab === "screenshots" &&
          (shots === null ? (
            <div className="hh-center">
              <Spinner />
            </div>
          ) : shown.length === 0 ? (
            <p className="hh-center muted">{h.noScreenshots}</p>
          ) : (
            <div className="hh-shots">
              {shown.map((s, i) => (
                <button key={`${s.device}/${s.name}`} data-nav className="hh-shot" onClick={() => setBig(i)}>
                  <ShotThumb gameKey={gameKey} shot={s} />
                  <span className="hh-shot-name">{s.takenAt ? <When at={s.takenAt} /> : s.name}</span>
                </button>
              ))}
            </div>
          ))}
      </main>
      <Hints items={[["a", tab === "achievements" ? h.select : h.open], ["rb", tab === "achievements" ? h.screenshots : h.achievements], ["b", h.back]]} />
      {big !== null && shown[big] && <BigShot gameKey={gameKey} shots={shown} at={big} onAt={setBig} onClose={() => setBig(null)} />}
    </>
  );
}

/** One achievement: its icon (its own, else the game's, else a trophy), name, what it asks, when it was unlocked. */
function AchRow({ gameKey, item, fallback }: { gameKey: string; item: AchievementItem; fallback: string | null | undefined }) {
  const a = useT().achievements;
  const [src, setSrc] = useState<string | null>(item.iconUrl);
  const [broken, setBroken] = useState(false);
  const ref = useRef<HTMLButtonElement>(null);
  // Local icons are read when the row comes into view.
  useEffect(() => {
    if (item.iconUrl || !item.hasIcon || !ref.current) return;
    const el = ref.current;
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        io.disconnect();
        achievementsApi.icon(gameKey, item.id).then(
          (u) => (u ? setSrc(u) : setBroken(true)),
          () => setBroken(true),
        );
      }
    });
    io.observe(el);
    return () => io.disconnect();
  }, [gameKey, item.id, item.iconUrl, item.hasIcon]);
  const own = !!(item.iconUrl || item.hasIcon) && !broken;
  const icon = own ? src : fallback;
  const locked = !item.unlockedAt;
  const secret = locked && item.hidden;
  return (
    <button ref={ref} data-nav className={`hh-list-row hh-ach${locked ? " locked" : ""}`} title={item.unlockedAt ? dateTime(item.unlockedAt) : undefined}>
      {icon ? <img src={icon} alt="" onError={() => setBroken(true)} /> : <span className="hh-ach-noicon">{<Icon name="trophy" size={26} />}</span>}
      <span className="hh-ach-text">
        <b>
          {secret ? a.hidden : item.name}
          {item.grade && <span className={`ach-tag ach-${item.grade}`}>{a.grades[item.grade]}</span>}
          {item.points != null && <span className="ach-tag">{a.pts(item.points)}</span>}
        </b>
        <small className="muted">{secret ? a.hiddenDesc : item.description}</small>
      </span>
      {item.unlockedAt && (
        <span className="muted">
          <When at={item.unlockedAt} />
        </span>
      )}
    </button>
  );
}

/** A screenshot's thumbnail: the one on this PC, else fetched (from the cloud) once it comes into view. */
function ShotThumb({ gameKey, shot }: { gameKey: string; shot: Shot }) {
  const [src, setSrc] = useState<string | null>(shot.thumbUrl);
  const ref = useRef<HTMLImageElement | HTMLDivElement | null>(null);
  useEffect(() => {
    if (src || !ref.current) return;
    const el = ref.current;
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        io.disconnect();
        api.screenshotFetch(gameKey, shot.device, shot.name, true).then(setSrc, () => undefined);
      }
    });
    io.observe(el);
    return () => io.disconnect();
  }, [gameKey, shot.device, shot.name, src]);
  return src ? <img src={src} alt="" loading="lazy" /> : <div className="hh-shot-wait" ref={(e) => void (ref.current = e)} />;
}

/** A screenshot large; LB / RB go to the one before or after, B closes. */
function BigShot({ gameKey, shots, at, onAt, onClose }: { gameKey: string; shots: Shot[]; at: number; onAt: (i: number) => void; onClose: () => void }) {
  const h = useT().handheld;
  const s = shots[at];
  const [src, setSrc] = useState<string | null>(s.thumbUrl);
  useEffect(() => {
    setSrc(s.thumbUrl);
    let live = true;
    api.screenshotFetch(gameKey, s.device, s.name, false).then(
      (u) => live && setSrc(u),
      () => undefined,
    );
    return () => void (live = false);
  }, [gameKey, s.device, s.name, s.thumbUrl]);
  useButtons({ b: onClose, lb: () => onAt((at - 1 + shots.length) % shots.length), rb: () => onAt((at + 1) % shots.length) });
  return (
    <div className="hh-dialog-back" data-nav-scope>
      <div className="hh-shot-big" role="dialog" aria-label={s.name}>
        {src ? <img src={src} alt="" /> : <Spinner />}
        <div className="hh-shot-bar">
          <span className="muted">
            {at + 1} / {shots.length}
            {s.deviceName && ` · ${s.deviceName}`}
            {s.takenAt && ` · ${dateTime(s.takenAt)}`}
          </span>
          <Hints
            items={[
              ["lb", h.prev],
              ["rb", h.next],
              ["b", h.back],
            ]}
          />
          <button data-nav data-autofocus className="hh-sr" onClick={onClose}>
            {h.back}
          </button>
        </div>
      </div>
    </div>
  );
}
