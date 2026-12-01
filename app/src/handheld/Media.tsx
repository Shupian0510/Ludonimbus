// Big screen: achievements and screenshots over every game (the desktop's
// 「成就与截图」, MediaHub.tsx), run with a controller. LT / RT switch
// between the two (LB / RB are the sections); A on a game opens its page,
// A on a screenshot shows it large.
import { useEffect, useState } from "react";
import { achievementsApi, type AchievementsView } from "../achievementsApi";
import { api, type GameView, type Overview } from "../api";
import { Spinner } from "../components/ui";
import { useT } from "../i18n";
import { focusFirst, Glyph, Hints, useButtons } from "./nav";

type Shot = { key: string; game: string; url: string; at: string | null };

export function Media({ overview, onOpen, onBack, onSection }: { overview: Overview; onOpen: (key: string) => void; onBack: () => void; onSection: (d: number) => void }) {
  const t = useT();
  const h = t.handheld;
  const [tab, setTab] = useState<"achievements" | "screenshots">("achievements");
  const [rows, setRows] = useState<Array<{ game: GameView; view: AchievementsView }> | null>(null);
  const [shots, setShots] = useState<Shot[] | null>(null);
  const [big, setBig] = useState<Shot | null>(null);

  useEffect(() => {
    let alive = true;
    if (tab === "achievements" && !rows) {
      Promise.all(
        overview.games.map(async (game) => {
          try {
            const view = await achievementsApi.view(game.key);
            return view.source && view.total > 0 ? { game, view } : null;
          } catch {
            return null;
          }
        }),
      ).then((list) => alive && setRows(list.filter((x): x is { game: GameView; view: AchievementsView } => !!x).sort((a, b) => b.view.unlocked / b.view.total - a.view.unlocked / a.view.total)));
    }
    if (tab === "screenshots" && !shots) {
      Promise.all(
        overview.games.map(async (game) => {
          try {
            const g = await api.screenshots(game.key);
            return g.shots.filter((s) => s.thumbUrl).map((s) => ({ key: game.key, game: game.name, url: s.thumbUrl as string, at: s.takenAt }));
          } catch {
            return [];
          }
        }),
      ).then((list) => alive && setShots(list.flat().sort((a, b) => (b.at ?? "").localeCompare(a.at ?? "")).slice(0, 60)));
    }
    return () => {
      alive = false;
    };
  }, [tab, overview.games, rows, shots]);

  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [tab, rows, shots]);
  // LT / RT: achievements or screenshots; LB / RB: the other sections.
  const flip = () => setTab(tab === "achievements" ? "screenshots" : "achievements");
  useButtons({
    lt: flip,
    rt: flip,
    lb: () => onSection(-1),
    rb: () => onSection(1),
    b: () => (big ? setBig(null) : onBack()),
  });

  return (
    <>
      <div className="hh-libbar">
        <Glyph b="lt" />
        <div className="hh-libtabs" role="tablist">
          <span role="tab" aria-selected={tab === "achievements"} className={tab === "achievements" ? "on" : ""}>
            {h.achievements}
          </span>
          <span role="tab" aria-selected={tab === "screenshots"} className={tab === "screenshots" ? "on" : ""}>
            {h.screenshots}
          </span>
        </div>
        <Glyph b="rt" />
      </div>
      <main className="hh-main">
        {tab === "achievements" &&
          (rows === null ? (
            <div className="hh-center">
              <Spinner />
            </div>
          ) : rows.length === 0 ? (
            <p className="hh-center muted">{h.noAchievements}</p>
          ) : (
            <div className="hh-list">
              {rows.map(({ game, view }) => (
                <button key={game.key} data-nav className="hh-list-row hh-ach-row" onClick={() => onOpen(game.key)}>
                  <span className="hh-ach-name">{game.name}</span>
                  <span className="hh-bar" aria-hidden>
                    <span style={{ width: `${Math.round((view.unlocked / view.total) * 100)}%` }} />
                  </span>
                  <span className="muted">
                    {view.unlocked} / {view.total}
                  </span>
                </button>
              ))}
            </div>
          ))}
        {tab === "screenshots" &&
          (shots === null ? (
            <div className="hh-center">
              <Spinner />
            </div>
          ) : shots.length === 0 ? (
            <p className="hh-center muted">{h.noScreenshots}</p>
          ) : (
            <div className="hh-shots">
              {shots.map((s) => (
                <button key={s.url} data-nav className="hh-shot" onClick={() => setBig(s)} title={s.game}>
                  <img src={s.url} alt="" loading="lazy" />
                  <span className="hh-shot-name">{s.game}</span>
                </button>
              ))}
            </div>
          ))}
      </main>
      {big && (
        <div className="hh-dialog hh-shot-big" data-nav-scope role="dialog" aria-label={big.game}>
          <img src={big.url} alt="" />
          <button data-nav data-autofocus onClick={() => setBig(null)}>
            {big.game}
          </button>
        </div>
      )}
      <Hints items={[["a", h.open], ["rt", tab === "achievements" ? h.screenshots : h.achievements], ["b", h.back]]} />
    </>
  );
}
