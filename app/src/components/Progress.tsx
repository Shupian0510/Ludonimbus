// The top of a game page's body (docs/ui-design.md, 4): only what waits for
// a choice, as two save cards side by side — saves that differ (cloud / this
// device; why, format.ts `conflictWords`), some saves missing here, newer
// saves of this version in the
// cloud, newer progress in another version — each with its one action.
// Nothing to decide: nothing here. The game's versions are the tabs at the
// top of the page (VersionSwitch), what this device has is in the action
// bar, and the other devices' and versions' saves are in the Saves tab.
//
// What a card shows is what its button does: the cloud's side is the
// version the check says a choice takes (`StatusReport.head`), and the
// choice carries it (`seenOf`). A save is "current" only when the saves
// here are exactly it (`currentOf`).
import { useEffect, useRef } from "react";
import { api, GameView, Overview, PlatformMark as Mark, SaveSources, SnapshotList, SnapshotSummary, StatusReport } from "../api";
import { useT } from "../i18n";
import { conflictWords } from "../format";
import { sceneIs } from "../scene";
import { ConvertChip, playedOf, SaveCompare, Side } from "./kit";
import { currentOf, syncedOf } from "./Saves";
import { convertedHow, useTakeHere } from "./SaveSources";
import { Alert, Button, Hint, Icon } from "./ui";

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
  /** The saves differ: go on with the cloud's (the one shown), or this device's. With some saves missing here too: the ones here are all there are. */
  onTakeCloud: () => Promise<void>;
  onUseLocal: () => Promise<void>;
  /** The cloud has newer saves of this version ("取回", the one shown). */
  onTakeNewer: () => Promise<void>;
  onDone: () => Promise<void>;
}) {
  const t = useT();
  const g = t.game;
  const m = t.sources;
  const sv = t.savelib;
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

  // The saves differ, and why (or which device to update for that): the two
  // with the same facts and weight, a button and what it does on each; the one
  // written later carries the badge, nothing more. Without saves here there is
  // one to take, and nothing to weigh it against.
  if (conflict && check?.head) {
    const cloud = check.head;
    const none = check.localFiles === 0;
    const words = conflictWords(check);
    const later = check.localAt ? (Date.parse(cloud.createdAt) > Date.parse(check.localAt) ? "cloud" : "here") : null;
    return (
      <section className="progress decide warn">
        <div className="progress-head">
          <Icon name="warn" />
          <b>{words.title}</b>
          <Hint text={words.hint} />
        </div>
        {check.olderApp && <Alert hint={g.unsure.olderHint}>{g.unsure.older(check.olderApp)}</Alert>}
        <SaveCompare
          arrow={none}
          there={{
            ...side(g.cloudSide, cloud, null),
            byPlace: true,
            role: "cloud",
            newer: !none && later === "cloud",
            plain: true,
            action: (
              <Button kind={none ? "primary" : undefined} icon="download" onClick={onTakeCloud} disabled={game.running} title={running}>
                {g.useCloud}
              </Button>
            ),
            note: none ? g.apart.noneNote : g.useCloudNote,
          }}
          here={{
            ...localSide(g.localSide),
            byPlace: true,
            role: "local",
            ...(!none && {
              newer: later === "here",
              plain: true,
              action: (
                <Button icon="upload" onClick={onUseLocal} disabled={game.running} title={running}>
                  {g.useLocal}
                </Button>
              ),
              note: g.useLocalNote,
            }),
          }}
        />
      </section>
    );
  }

  // Some saves are missing here (the folder they belong in isn't there) and
  // the others aren't: which folder, what is written back, or that the ones
  // here are all there are. The cloud's side is the save this device is at,
  // or a newer one.
  if (check?.status === "savesMissing" && check.localFiles > 0 && check.head) {
    const newerThere = check.head.id !== check.lastSyncedId;
    return (
      <section className="progress decide warn">
        <div className="progress-head">
          <Icon name="warn" />
          <b>{t.format.someMissing}</b>
          <Hint text={g.someMissing.hint(check.missing ?? [])} />
        </div>
        <SaveCompare
          there={{
            ...side(g.cloudSide, check.head, null, { newer: newerThere, role: "cloud", byPlace: true }),
            action: (
              <Button kind="primary" icon="download" onClick={onTakeNewer} disabled={game.running} title={running}>
                {sv.addTitle}
              </Button>
            ),
            note: newerThere ? g.useCloudNote : g.someMissing.back,
          }}
          here={{
            ...localSide(hereName, { tag: m.here }),
            role: "local",
            action: (
              <Button icon="upload" onClick={onUseLocal} disabled={game.running} title={running}>
                {g.useLocal}
              </Button>
            ),
            note: g.someMissing.keep,
          }}
        />
      </section>
    );
  }

  // Newer saves of this version in the cloud (another device played on), or
  // all saves missing here: take the one shown.
  if (cloudNewer && check?.head) {
    return (
      <section className="progress decide">
        <SaveCompare
          there={{
            ...side(g.cloudSide, check.head, base, { newer: true, role: "cloud", byPlace: true }),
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
    const convert = convertedHow(newer.source);
    return (
      <section className="progress decide">
        <SaveCompare
          there={{
            ...side(newer.source.name, newer.snapshot, base ?? newer.here, { newer: true }),
            action: (
              <span className="progress-actions">
                <Button kind="primary" onClick={() => take(newer.source, newer.snapshot)} disabled={game.running} title={running}>
                  {m.takeHere}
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

  // Nothing to decide.
  return null;
}
