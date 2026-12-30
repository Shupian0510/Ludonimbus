// 「最近删除」 over every game (docs/ui-design.md, section 3): games deleted
// from the library (only in the cloud; cloudtrash.rs) and saves deleted in
// the last 30 days, newest first. A game goes back into the library or goes
// for good; a save back into its game's history or for good. Opened from
// Settings → 常规与同步; each game's own deleted saves are in its 「存档」 tab.
import { useCallback, useEffect, useMemo, useState } from "react";
import { api, errorText, type CloudOnlyView, type GameView, type Overview, type TrashedSnapshot } from "../api";
import { bytes, relTime } from "../format";
import { msg, useT } from "../i18n";
import { DeviceChip, PlatformMark, Stat, When } from "./kit";
import { Cover } from "./Library";
import { Button, Empty, focusAnchor, Skeleton, useUi } from "./ui";

interface Entry {
  game: GameView;
  item: TrashedSnapshot;
}

/** A game deleted from the library: its versions in the cloud, one row. */
interface Gone {
  family: string;
  name: string;
  cover: string | null;
  keys: string[];
  /** When it was deleted (the `del:` tag on its card). */
  at: string | null;
}

const TRASH_DAYS = 30;

/** The last time, on a card made of several that were deleted (they are written alike, so they compare as text). */
const deletedAt = (v: CloudOnlyView) => {
  const times = (v.shelves ?? []).filter((s) => s.startsWith("del:")).map((s) => s.slice(4));
  return times.sort()[times.length - 1] ?? null;
};

function goneGames(list: CloudOnlyView[]): Gone[] {
  const byFamily = new Map<string, Gone>();
  for (const v of list) {
    const at = deletedAt(v);
    const g = byFamily.get(v.family);
    if (!g) {
      byFamily.set(v.family, { family: v.family, name: v.name, cover: v.art.cover, keys: [v.key], at });
    } else {
      g.keys.push(v.key);
      g.cover ??= v.art.cover;
      if (at && (!g.at || at > g.at)) g.at = at;
    }
  }
  return [...byFamily.values()].sort((a, b) => (b.at ?? "").localeCompare(a.at ?? ""));
}

export function RecentlyDeleted({ overview, onChanged }: { overview: Overview; onChanged: (keys: string[]) => Promise<void> }) {
  const t = useT();
  const r = t.trash;
  const ui = useUi();
  const [list, setList] = useState<Entry[] | null>(null);
  const gone = useMemo(() => goneGames(overview.deleted), [overview.deleted]);

  const load = useCallback(async () => {
    if (overview.cloud.kind === "none") return setList([]);
    const results = await Promise.all(
      overview.games.map((g) =>
        api.deletedSnapshots(g.key).then(
          (items) => items.map((item) => ({ game: g, item })),
          () => [],
        ),
      ),
    );
    setList(results.flat().sort((a, b) => b.item.deletedAt.localeCompare(a.item.deletedAt)));
  }, [overview.games, overview.cloud.kind]);

  useEffect(() => {
    void load();
  }, [load]);

  const restore = async (e: Entry) => {
    try {
      await api.restoreDeletedSnapshot(e.game.key, e.item.snapshot.id);
      ui.toast(msg().trash.restored, "ok");
      await load();
      await onChanged([e.game.key]);
    } catch (err) {
      ui.toast(errorText(err), "bad");
    }
  };

  const purge = async (e: Entry) => {
    const ok = await ui.confirm({ title: r.purge, text: r.purgeConfirm, confirm: r.purge, danger: true, anchor: focusAnchor() });
    if (!ok) return;
    try {
      await api.purgeDeletedSnapshot(e.game.key, e.item.snapshot.id);
      ui.toast(msg().trash.purged, "ok");
      await load();
    } catch (err) {
      ui.toast(errorText(err), "bad");
    }
  };

  const restoreGame = async (g: Gone) => {
    try {
      await api.restoreCloudGames(g.keys);
      ui.toast(msg().trash.gameRestored(g.name), "ok");
      await onChanged([]);
    } catch (err) {
      ui.toast(errorText(err), "bad");
    }
  };

  const purgeGame = async (g: Gone) => {
    const ok = await ui.confirm({ title: r.purge, text: r.purgeGameConfirm(g.name), confirm: r.purge, danger: true });
    if (!ok) return;
    try {
      let back = false;
      for (const key of g.keys) back = (await api.purgeCloudGame(key)) || back;
      ui.toast(back ? msg().trash.gameBack(g.name) : msg().trash.gamePurged(g.name), back ? "info" : "ok");
      await onChanged([]);
    } catch (err) {
      ui.toast(errorText(err), "bad");
    }
  };

  /** Days until a game deleted at `at` goes for good. */
  const left = (at: string | null) => (at ? TRASH_DAYS - Math.floor((Date.now() - Date.parse(at)) / 86_400_000) : TRASH_DAYS);

  if (!list) return <Skeleton count={3} />;
  if (list.length === 0 && gone.length === 0) {
    return (
      <Empty icon="trash" title={r.title}>
        <p className="muted">{r.empty}</p>
      </Empty>
    );
  }
  return (
    <div className="sync-list">
      <p className="muted small">{r.hint}</p>
      {gone.length > 0 && <h4 className="trash-head">{r.games}</h4>}
      {gone.map((g) => (
        <div key={`game-${g.family}`} className="panel sync-row">
          <div className="sync-game static">
            <span className="sync-thumb">
              <Cover name={g.name} cover={g.cover} />
            </span>
            <span className="sync-meta">
              <b>{g.name}</b>
              <span className="sync-sub">
                <span>{r.gameDeleted(relTime(g.at))}</span>
                <span className="muted">{r.daysLeft(left(g.at))}</span>
              </span>
            </span>
          </div>
          <div className="sync-acts">
            <Button small icon="restore" onClick={() => restoreGame(g)}>
              {r.restoreGame}
            </Button>
            <Button small kind="danger" icon="trash" onClick={() => purgeGame(g)}>
              {r.purge}
            </Button>
          </div>
        </div>
      ))}
      {gone.length > 0 && list.length > 0 && <h4 className="trash-head">{r.savesHead}</h4>}
      {list.map((e) => (
        <div key={`${e.game.key}-${e.item.snapshot.id}`} className="panel sync-row">
          <div className="sync-game static">
            <span className="sync-thumb">
              <Cover name={e.game.name} cover={e.game.art.cover} />
            </span>
            <span className="sync-meta">
              <b>{e.game.name}</b>
              <span className="sync-sub">
                <PlatformMark label={e.item.snapshot.platform ?? "PC"} />
                <When at={e.item.snapshot.createdAt} />
                <DeviceChip name={e.item.snapshot.deviceName} here={e.item.snapshot.deviceName === overview.deviceName} />
                <Stat icon="file">{bytes(e.item.snapshot.totalSize)}</Stat>
              </span>
            </span>
          </div>
          <div className="sync-acts">
            <Button small icon="restore" onClick={() => restore(e)}>
              {r.restore}
            </Button>
            <Button small kind="danger" icon="trash" onClick={() => purge(e)}>
              {r.purge}
            </Button>
          </div>
        </div>
      ))}
    </div>
  );
}
