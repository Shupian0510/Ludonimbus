// Media Hub: cross-game Achievements wall & cloud-synced Screenshots gallery.
// Replaces the legacy standalone Collection page (Finished & Archived shelves
// now live directly inside Library's filter bar).
import { useCallback, useEffect, useMemo, useState } from "react";
import { api, CollectionStats, errorText, GameView, Overview, Shot } from "../api";
import { achievementsApi, AchievementsView } from "../achievementsApi";
import { dateTime, duration } from "../format";
import { useT } from "../i18n";
import { cardsOf, Cover } from "./Library";
import { DeviceChip, When } from "./kit";
import { Badge, Button, Empty, Hint, Icon, Modal, ProgressBar, Skeleton, useUi } from "./ui";

type MediaTab = "achievements" | "screenshots";

interface GameAch {
  game: GameView;
  view: AchievementsView;
}

interface GlobalShot {
  game: GameView;
  shot: Shot;
}

export function MediaHub({ overview, onOpen }: { overview: Overview; onOpen: (key: string) => void }) {
  const t = useT();
  const m = t.media;
  const c = t.collection;
  const ui = useUi();
  const [tab, setTab] = useState<MediaTab>("achievements");
  const [stats, setStats] = useState<CollectionStats | null>(null);
  const [achRows, setAchRows] = useState<GameAch[] | null>(null);
  const [shots, setShots] = useState<GlobalShot[] | null>(null);
  const [shotGame, setShotGame] = useState<string>("all");
  const [lightbox, setLightbox] = useState<{ item: GlobalShot; url: string | null } | null>(null);

  const cards = useMemo(() => cardsOf(overview), [overview]);
  const totalSecs = useMemo(() => cards.reduce((n, card) => n + card.secs, 0), [cards]);
  const pct = stats && stats.achievementsTotal > 0 ? Math.round((stats.achievementsUnlocked / stats.achievementsTotal) * 100) : null;

  useEffect(() => {
    api.collectionStats().then(setStats, () => setStats(null));
  }, [overview]);

  // Load cross-game achievements lazily.
  useEffect(() => {
    if (tab !== "achievements") return;
    let alive = true;
    Promise.all(
      overview.games.map(async (game) => {
        try {
          const view = await achievementsApi.view(game.key);
          return view.source && view.total > 0 ? { game, view } : null;
        } catch {
          return null;
        }
      }),
    ).then((list) => {
      if (!alive) return;
      const valid = list.filter((x): x is GameAch => x !== null).sort((a, b) => b.view.unlocked / Math.max(1, b.view.total) - a.view.unlocked / Math.max(1, a.view.total));
      setAchRows(valid);
    });
    return () => {
      alive = false;
    };
  }, [tab, overview.games]);

  // Load cross-game screenshots lazily when Screenshots tab opens.
  const loadShots = useCallback(async () => {
    const list = await Promise.all(
      overview.games.map(async (game) => {
        try {
          const g = await api.screenshots(game.key);
          return g.shots.map((shot) => ({ game, shot }));
        } catch {
          return [];
        }
      }),
    );
    const flat = list.flat().sort((a, b) => (b.shot.takenAt ?? "").localeCompare(a.shot.takenAt ?? ""));
    setShots(flat);
  }, [overview.games]);

  useEffect(() => {
    if (tab === "screenshots") void loadShots();
  }, [tab, loadShots]);

  const shotGames = useMemo(() => {
    if (!shots) return [];
    const seen = new Map<string, { key: string; name: string; count: number }>();
    for (const s of shots) {
      const cur = seen.get(s.game.key);
      if (cur) cur.count++;
      else seen.set(s.game.key, { key: s.game.key, name: s.game.name, count: 1 });
    }
    return [...seen.values()];
  }, [shots]);

  const visibleShots = useMemo(() => {
    if (!shots) return [];
    return shotGame === "all" ? shots : shots.filter((s) => s.game.key === shotGame);
  }, [shots, shotGame]);

  const openShot = async (item: GlobalShot) => {
    setLightbox({ item, url: item.shot.thumbUrl });
    try {
      const full = await api.screenshotFetch(item.game.key, item.shot.device, item.shot.name, false);
      setLightbox((cur) => (cur?.item === item ? { item, url: full } : cur));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <div className="page media-hub">
      <header className="page-head">
        <div>
          <h1>{m.title}</h1>
          <p className="muted">{m.subtitle}</p>
        </div>
      </header>

      <div className="stats">
        <div className="stat">
          <span className="muted small">
            <Icon name="clock" size={13} /> {c.playtime}
          </span>
          <b>{totalSecs > 0 ? duration(totalSecs) : "—"}</b>
        </div>
        <div className="stat">
          <span className="muted small">{c.games}</span>
          <b>{cards.length}</b>
        </div>
        <div className="stat">
          <span className="muted small">
            {c.achievements} {stats && stats.achievementsTotal > 0 && <Hint text={c.achievementsHint(stats.achievementsUnlocked, stats.achievementsTotal)} />}
          </span>
          <b>{pct === null ? "—" : `${pct}%`}</b>
        </div>
      </div>

      <div className="tabs media-tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "achievements"} className={tab === "achievements" ? "on" : ""} onClick={() => setTab("achievements")}>
          <Icon name="trophy" size={15} />
          {m.tabAchievements}
          {achRows && <span className="tab-count">{achRows.length}</span>}
        </button>
        <button type="button" role="tab" aria-selected={tab === "screenshots"} className={tab === "screenshots" ? "on" : ""} onClick={() => setTab("screenshots")}>
          <Icon name="image" size={15} />
          {m.tabScreenshots}
          {shots && <span className="tab-count">{shots.length}</span>}
        </button>
      </div>

      {tab === "achievements" && (
        <div className="media-pane" key="achievements">
          {!achRows ? (
            <Skeleton count={3} />
          ) : achRows.length === 0 ? (
            <Empty icon="trophy" title={m.tabAchievements}>
              <p className="muted">{m.noAchievements}</p>
            </Empty>
          ) : (
            <div className="ach-wall">
              {achRows.map(({ game, view }) => {
                const ratio = view.total > 0 ? view.unlocked / view.total : 0;
                const recent = view.items
                  .filter((i) => i.unlockedAt)
                  .sort((a, b) => (b.unlockedAt ?? "").localeCompare(a.unlockedAt ?? ""))
                  .slice(0, 3);
                return (
                  <section key={game.key} className="panel ach-card">
                    <div className="ach-card-head">
                      <button type="button" className="sync-game" onClick={() => onOpen(game.key)}>
                        <span className="sync-thumb">
                          <Cover name={game.name} cover={game.art.cover} />
                        </span>
                        <span className="sync-meta">
                          <b>{game.name}</b>
                          <span className="sync-sub">
                            <span className="muted small">
                              {view.unlocked} / {view.total} ({Math.round(ratio * 100)}%)
                            </span>
                            {view.pointsTotal > 0 && (
                              <Badge tone="info">
                                {view.points} / {view.pointsTotal}
                              </Badge>
                            )}
                          </span>
                        </span>
                      </button>
                      <Button small kind="ghost" onClick={() => onOpen(game.key)}>
                        {m.openGame}
                      </Button>
                    </div>
                    <ProgressBar value={ratio} />
                    {recent.length > 0 && (
                      <div className="ach-recent">
                        {recent.map((item) => (
                          <div key={item.id} className="ach-recent-item">
                            <Icon name="trophy" size={13} />
                            <span className="ach-recent-name">{item.name}</span>
                            {item.unlockedAt && <When at={item.unlockedAt} />}
                          </div>
                        ))}
                      </div>
                    )}
                  </section>
                );
              })}
            </div>
          )}
        </div>
      )}

      {tab === "screenshots" && (
        <div className="media-pane" key="screenshots">
          {!shots ? (
            <Skeleton kind="card" count={6} />
          ) : shots.length === 0 ? (
            <Empty icon="image" title={m.tabScreenshots}>
              <p className="muted">{m.noScreenshots}</p>
            </Empty>
          ) : (
            <>
              {shotGames.length > 1 && (
                <div className="chips media-chips">
                  <button type="button" className={`chip${shotGame === "all" ? " on" : ""}`} onClick={() => setShotGame("all")}>
                    {m.allGames}
                    <span className="chip-count">{shots.length}</span>
                  </button>
                  {shotGames.map((g) => (
                    <button type="button" key={g.key} className={`chip${shotGame === g.key ? " on" : ""}`} onClick={() => setShotGame(g.key)}>
                      {g.name}
                      <span className="chip-count">{g.count}</span>
                    </button>
                  ))}
                </div>
              )}
              <div className="media-shots-grid">
                {visibleShots.map((item) => (
                  <button
                    type="button"
                    key={`${item.game.key}-${item.shot.device}-${item.shot.name}`}
                    className="shot media-shot"
                    onClick={() => openShot(item)}
                  >
                    <ShotThumb item={item} />
                    <div className="media-shot-foot">
                      <b className="media-shot-game">{item.game.name}</b>
                      <span className="muted small">
                        {item.shot.deviceName ?? item.shot.device} · {item.shot.takenAt ? dateTime(item.shot.takenAt) : ""}
                      </span>
                    </div>
                  </button>
                ))}
              </div>
            </>
          )}
        </div>
      )}

      {lightbox && (
        <Modal title={lightbox.item.game.name} wide dismiss="light" onClose={() => setLightbox(null)}>
          <div className="lightbox-body">
            {lightbox.url ? <img src={lightbox.url} alt={lightbox.item.shot.name} className="lightbox-img" /> : <Skeleton kind="card" count={1} />}
            <div className="row space lightbox-meta">
              <span className="row">
                <DeviceChip name={lightbox.item.shot.deviceName ?? lightbox.item.shot.device} here={lightbox.item.shot.deviceName === overview.deviceName} />
                {lightbox.item.shot.takenAt && <span className="muted small">{dateTime(lightbox.item.shot.takenAt)}</span>}
              </span>
              <Button
                small
                kind="secondary"
                icon="folder"
                onClick={() => api.screenshotReveal(lightbox.item.game.key, lightbox.item.shot.device, lightbox.item.shot.name).catch((e) => ui.toast(errorText(e), "bad"))}
              >
                {t.screenshots.reveal}
              </Button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}

function ShotThumb({ item }: { item: GlobalShot }) {
  const [url, setUrl] = useState<string | null>(item.shot.thumbUrl);
  useEffect(() => {
    if (url) return;
    let alive = true;
    api.screenshotFetch(item.game.key, item.shot.device, item.shot.name, true).then(
      (u) => alive && setUrl(u),
      () => undefined,
    );
    return () => {
      alive = false;
    };
  }, [item, url]);
  return <div className="media-shot-box">{url ? <img src={url} alt="" loading="lazy" decoding="async" /> : <Icon name="image" size={24} />}</div>;
}
