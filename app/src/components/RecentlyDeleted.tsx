// 「最近删除」 over every game (docs/ui-design.md, section 3): saves deleted in
// the last 30 days, newest first, each put back into its game's history or
// deleted for good. Opened from Settings → 常规与同步; each game's own list
// is in its 「存档」 tab.
import { useCallback, useEffect, useState } from "react";
import { api, errorText, type GameView, type Overview, type TrashedSnapshot } from "../api";
import { bytes } from "../format";
import { msg, useT } from "../i18n";
import { DeviceChip, PlatformMark, Stat, When } from "./kit";
import { Cover } from "./Library";
import { Button, Empty, focusAnchor, Skeleton, useUi } from "./ui";

interface Entry {
  game: GameView;
  item: TrashedSnapshot;
}

export function RecentlyDeleted({ overview, onChanged }: { overview: Overview; onChanged: (keys: string[]) => Promise<void> }) {
  const t = useT();
  const r = t.trash;
  const ui = useUi();
  const [list, setList] = useState<Entry[] | null>(null);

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

  if (!list) return <Skeleton count={3} />;
  if (list.length === 0) {
    return (
      <Empty icon="trash" title={r.title}>
        <p className="muted">{r.empty}</p>
      </Empty>
    );
  }
  return (
    <div className="sync-list">
      <p className="muted small">{r.hint}</p>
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
