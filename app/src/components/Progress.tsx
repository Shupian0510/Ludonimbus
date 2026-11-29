// The top of a game page (docs/ui-design.md, 4): where the game's progress
// is. When something waits for a choice it is two save cards side by side —
// both changed (cloud / this device), newer saves of this version in the
// cloud, newer progress in another version — each with its one action.
// Otherwise what this device has (the save it is at, or progress not
// uploaded yet, or no saves), the cloud's newest on its own when that isn't
// it, and the newest save of each other source (another version, a device
// that keeps its own), each one click from being taken here.
//
// What a card shows is what its button does: the cloud's side is the
// version the check says a choice takes (`StatusReport.head`), and the
// choice carries it (`seenOf`). A save is "current" only when the saves
// here are exactly it (`currentOf`).
import { useEffect, useRef } from "react";
import { api, GameView, Overview, PlatformMark as Mark, SaveSource, SaveSources, SnapshotList, SnapshotSummary, StatusReport } from "../api";
import { useT } from "../i18n";
import { sceneIs } from "../scene";
import { cmpOf, ConvertChip, Pill, playedOf, SaveCard, SaveCompare, Side } from "./kit";
import { currentOf, isSide, syncedOf } from "./Saves";
import { useTakeHere } from "./SaveSources";
import { Button, Hint, Icon } from "./ui";

export function Progress({
  game,
  overview,
  check,
  data,
  sources,
  newerGone,
  onDismissNewer,
  onTakeCloud,
  onUseLocal,
  onTakeNewer,
  onDone,
}: {
  game: GameView;
  overview: Overview;
  check?: StatusReport;
  data: SnapshotList | null;
  sources: SaveSources | null;
  /** The newer progress elsewhere was waved off on this page. */
  newerGone: boolean;
  onDismissNewer: () => void;
  /** Both changed: keep the cloud's (the one shown), or this device's. */
  onTakeCloud: () => Promise<void>;
  onUseLocal: () => Promise<void>;
  /** The cloud has newer saves of this version ("取回", the one shown). */
  onTakeNewer: () => Promise<void>;
  onDone: () => Promise<void>;
}) {
  const t = useT();
  const g = t.game;
  const m = t.sources;
  const k = t.kit;
  const tooNew = [...(data?.tooNew ?? []), ...(sources?.tooNew ?? [])];
  const { take, dialog } = useTakeHere(game, overview, onDone, tooNew);
  const marks: Record<string, Mark> = { ...(sources?.platforms ?? {}), ...(data?.platforms ?? {}) };
  // The save the saves here are, by content; else nothing is "current".
  const here = currentOf(data, check?.localHash);
  // What deltas are measured from when the saves here are none of the saves: the one this device synced last.
  const base = here ?? syncedOf(data);
  const herePlatform = sources?.herePlatform ?? here?.platform ?? "";
  const hereName = sources?.hereName ?? marks[herePlatform]?.label ?? game.name;
  const running = game.running ? t.savelib.running : undefined;

  /** A save as one side of a card. */
  const side = (name: string, s: SnapshotSummary, other: SnapshotSummary | null, extra: Partial<Side> = {}): Side => ({
    name,
    mark: marks[s.platform ?? ""],
    device: s.deviceName,
    mine: s.deviceId === overview.deviceId,
    at: s.createdAt,
    playtime: s.playtime,
    played: playedOf(s, other),
    size: s.totalSize,
    files: s.fileCount,
    ...extra,
  });
  /** The saves on this device as the last check found them: the same facts a save has. */
  const localSide = (name: string, extra: Partial<Side> = {}): Side =>
    check && check.localFiles === 0
      ? { name, empty: true, emptyText: k.noSavesHere, ...extra }
      : {
          name,
          mark: marks[herePlatform],
          device: overview.deviceName,
          mine: true,
          at: check?.localAt ?? null,
          playtime: game.playtime.totalSecs || null,
          size: check?.localSize ?? null,
          files: check?.localFiles ?? null,
          ...extra,
        };
  /**
   * What this device has, said plainly: the save it is (`tag` on it), else
   * the saves here not uploaded yet, else none here; before anything was
   * looked at, the save it synced last as just that.
   */
  const hereSide = (tag: string, tagTone?: "ok"): Side | null => {
    if (here) return side(hereName, here, null, { tag, tagTone });
    if (!check?.localHash) {
      const synced = syncedOf(data);
      return synced ? side(hereName, synced, null, { tag: k.lastSynced }) : null;
    }
    if (check.localFiles === 0) return localSide(hereName, { tag: m.here });
    // The list of saves was read: none is what's here. Not read: nothing to say about it.
    return localSide(hereName, data ? { tag: k.notUploaded, tagTone: "info" } : { tag: m.here });
  };

  const conflict = check?.status === "conflict" || !!game.conflict;
  const cloudNewer = check?.status === "cloudNewer" || check?.status === "canRestore" || check?.status === "savesMissing";
  const newer = !newerGone ? sources?.newer : undefined;
  // Browser preview (`?scene=migrate…`): the migration screen opens on the newer progress.
  const sceneOpened = useRef(false);
  useEffect(() => {
    if (!newer || sceneOpened.current || !sceneIs("migrate", "migrate-xbox", "migrate-pick")) return;
    sceneOpened.current = true;
    take(newer.source, newer.snapshot);
  }, [newer]);

  // Both changed: the two saves with the same facts and weight, a button and
  // what it does on each; the one written later carries the badge, nothing more.
  if (conflict && check?.head) {
    const cloud = check.head;
    const later = check.localAt ? (Date.parse(cloud.createdAt) > Date.parse(check.localAt) ? "cloud" : "here") : null;
    return (
      <section className="progress decide warn">
        <div className="progress-head">
          <Icon name="warn" />
          <b>{g.conflictTitle}</b>
          <Hint text={g.conflictHint} />
        </div>
        <SaveCompare
          arrow={false}
          there={{
            ...side(g.cloudSide, cloud, null),
            role: "cloud",
            newer: later === "cloud",
            plain: true,
            action: (
              <Button icon="download" onClick={onTakeCloud} disabled={game.running} title={running}>
                {g.useCloud}
              </Button>
            ),
            note: g.useCloudNote,
          }}
          here={{
            ...localSide(g.localSide),
            role: "local",
            newer: later === "here",
            plain: true,
            action: (
              <Button icon="upload" onClick={onUseLocal} disabled={game.running} title={running}>
                {g.useLocal}
              </Button>
            ),
            note: g.useLocalNote,
          }}
        />
      </section>
    );
  }

  // Newer saves of this version in the cloud (another device played on), or
  // saves missing here: take the one shown.
  if (cloudNewer && check?.head) {
    return (
      <section className="progress decide">
        <SaveCompare
          there={{
            ...side(g.cloudSide, check.head, base, { newer: true, role: "cloud" }),
            action: (
              <Button kind="primary" icon="download" onClick={onTakeNewer} disabled={game.running} title={running}>
                {t.policy.take}
              </Button>
            ),
            note: g.useCloudNote,
          }}
          here={hereSide(m.here) ? { ...hereSide(m.here)!, role: "local" } : { name: hereName, role: "local", empty: true, tag: m.here }}
        />
      </section>
    );
  }

  // Newer progress in another version: take it, or say no (it isn't offered again).
  if (newer) {
    const convert = newer.source.take.kind === "convert" ? m.convertHint(newer.source.take.how) : null;
    return (
      <section className="progress decide">
        <SaveCompare
          there={{
            ...side(newer.source.name, newer.snapshot, base ?? newer.here, { newer: true }),
            action: (
              <span className="progress-actions">
                <Button kind="primary" onClick={() => take(newer.source, newer.snapshot)} disabled={game.running} title={running}>
                  {m.take}
                </Button>
                <Button
                  kind="ghost"
                  onClick={() => {
                    api.dismissNewer(game.key, newer.snapshot.id).catch(() => undefined);
                    onDismissNewer();
                  }}
                >
                  {m.notNow}
                </Button>
                {convert && <ConvertChip hint={convert} />}
              </span>
            ),
          }}
          here={hereSide(m.here) ?? { name: newer.hereName, empty: true, tag: m.here }}
        />
        {dialog}
      </section>
    );
  }

  // Nothing to decide: what this device has, the cloud's newest on its own
  // when that isn't it, and the newest save of each other source.
  const mine = hereSide(t.saves.current, "ok");
  const head = data?.snapshots.find((s) => s.head && !s.incomplete) ?? data?.snapshots.find((s) => !isSide(s) && !s.incomplete) ?? null;
  const cloudCard = head && head.id !== here?.id && check?.localHash ? head : null;
  const others = (sources?.sources ?? []).map((src) => ({ src, s: src.snapshots.find((x) => x.head && !x.incomplete) ?? src.snapshots[0] })).filter((x) => !!x.s);
  if (!mine && !cloudCard && others.length === 0) return null;
  const takeButton = (src: SaveSource, s: SnapshotSummary) => {
    const never = src.take.kind === "never" ? src.take.reason : null;
    const same = !!here && s.contentHash === here.contentHash;
    if (same) return <Pill tone="ok">{t.saves.current}</Pill>;
    return (
      <span className="progress-actions">
        <Button small onClick={() => take(src, s)} disabled={game.running || !!never || !!s.incomplete} title={running}>
          {m.takeHere}
        </Button>
        {never && <Hint text={never} />}
      </span>
    );
  };
  return (
    <section className="progress">
      <div className="progress-cards">
        {mine && <SaveCard side={mine} />}
        {cloudCard && <SaveCard side={side(g.cloudSide, cloudCard, null)} />}
        {others.map(({ src, s }) => (
          <SaveCard
            key={src.id}
            side={side(src.name, s, base, {
              newer: cmpOf(s, base)?.kind === "newer" && src.kind === "version",
              tag: src.kind === "device" ? m.ownTag : src.kind === "shared" ? m.sharedTag : undefined,
              action: takeButton(src, s),
            })}
          />
        ))}
      </div>
      {dialog}
    </section>
  );
}
