// Sync Center: one operational home for pending conflicts & fetches,
// cross-version save migration + .lnsave imports, and the 30-day recycle bin.
import { useCallback, useEffect, useMemo, useState } from "react";
import { api, errorText, GameView, Overview, seenOf, StatusReport, TrashedSnapshot } from "../api";
import { bytes, healthText, outcomeText, statusInfo } from "../format";
import { msg, useT } from "../i18n";
import { Cover, cardsOf } from "./Library";
import { MigrateDialog } from "./Migrate";
import { variantLabel } from "./SaveLibrary";
import { uploadAll } from "./SyncPolicy";
import { DeviceChip, Pill, PlatformMark, Stat, When } from "./kit";
import { Badge, Button, Empty, focusAnchor, Hint, Icon, Skeleton, useUi } from "./ui";

type SyncTab = "attention" | "migration" | "trash";

interface TrashEntry {
  game: GameView;
  item: TrashedSnapshot;
}

export function SyncCenter({
  overview,
  checks,
  checking,
  onOpen,
  onChanged,
  onChecks,
  onRefresh,
  onSettings,
}: {
  overview: Overview;
  checks: Record<string, StatusReport>;
  checking: Record<string, boolean>;
  onOpen: (key: string) => void;
  onChanged: (keys: string[]) => Promise<void>;
  onChecks: (reports: Record<string, StatusReport>) => Promise<void>;
  onRefresh: () => Promise<void>;
  onSettings: () => void;
}) {
  const t = useT();
  const sc = t.syncCenter;
  const ui = useUi();
  const [tab, setTab] = useState<SyncTab>("attention");
  const [syncingAll, setSyncingAll] = useState<string | null>(null);
  const [migrating, setMigrating] = useState<{ fromKey: string; targetKey: string } | null>(null);
  const [importKey, setImportKey] = useState<string>(() => overview.games[0]?.key ?? "");
  const [trash, setTrash] = useState<TrashEntry[] | null>(null);
  const [trashLoading, setTrashLoading] = useState(false);

  useEffect(() => {
    if (!importKey && overview.games[0]) setImportKey(overview.games[0].key);
  }, [overview.games, importKey]);

  // Classify games requiring user attention, sorted by urgency.
  const queue = useMemo(() => {
    const items: {
      game: GameView;
      check?: StatusReport;
      kind: "conflict" | "pull" | "upload" | "health";
      rank: number;
      label: string;
      tone: "warn" | "info" | "bad";
    }[] = [];

    for (const g of overview.games) {
      if (g.running) continue;
      const chk = checks[g.key];
      const st = chk?.status;
      const health = healthText(g.health);
      const badHealth = (!!g.steam && (health.tone === "warn" || health.tone === "bad")) || (!!g.exe && !g.exeExists);

      if (st === "conflict" || !!g.conflict) {
        items.push({ game: g, check: chk, kind: "conflict", rank: 1, label: t.format.status.conflict, tone: "warn" });
      } else if (st === "savesMissing") {
        items.push({ game: g, check: chk, kind: "pull", rank: 2, label: t.format.status.savesMissing, tone: "warn" });
      } else if (st === "error") {
        items.push({ game: g, check: chk, kind: "conflict", rank: 3, label: t.format.status.error, tone: "bad" });
      } else if ((st === "cloudNewer" || st === "canRestore") && !g.autoPull) {
        items.push({ game: g, check: chk, kind: "pull", rank: 4, label: statusInfo(st).label, tone: "info" });
      } else if (st === "localChanged" || st === "notUploaded" || g.pending > 0) {
        items.push({
          game: g,
          check: chk,
          kind: "upload",
          rank: 5,
          label: st ? statusInfo(st).label : t.format.status.localChanged,
          tone: "info",
        });
      } else if (badHealth) {
        items.push({ game: g, check: chk, kind: "health", rank: 6, label: t.library.needsAttention, tone: "warn" });
      }
    }
    return items.sort((a, b) => a.rank - b.rank || a.game.name.localeCompare(b.game.name));
  }, [overview.games, checks, t]);

  const counts = useMemo(
    () => ({
      conflict: queue.filter((x) => x.kind === "conflict").length,
      pull: queue.filter((x) => x.kind === "pull").length,
      upload: queue.filter((x) => x.kind === "upload").length,
      health: queue.filter((x) => x.kind === "health").length,
    }),
    [queue],
  );

  // Multi-version families eligible for cross-version migration.
  const families = useMemo(() => cardsOf(overview).filter((c) => c.members.length > 1), [overview]);

  // Load 30-day deleted snapshots across local games when Trash tab opens.
  const loadTrash = useCallback(async () => {
    if (overview.cloud.kind === "none") {
      setTrash([]);
      return;
    }
    setTrashLoading(true);
    try {
      const results = await Promise.all(
        overview.games.map(async (g) => {
          try {
            const list = await api.deletedSnapshots(g.key);
            return list.map((item) => ({ game: g, item }));
          } catch {
            return [];
          }
        }),
      );
      const flat = results.flat().sort((a, b) => b.item.deletedAt.localeCompare(a.item.deletedAt));
      setTrash(flat);
    } finally {
      setTrashLoading(false);
    }
  }, [overview.games, overview.cloud.kind]);

  useEffect(() => {
    if (tab === "trash") void loadTrash();
  }, [tab, loadTrash]);

  const uploadEverything = async () => {
    if (overview.cloud.kind === "none") {
      ui.toast(msg().library.noCloud, "warn");
      return;
    }
    setSyncingAll("");
    try {
      const r = await uploadAll(overview.games, setSyncingAll);
      await onChecks(r.reports);
      ui.toast(
        msg().source.summary(msg().policy.everything, r),
        r.failed.length ? "bad" : r.conflicts ? "warn" : "ok",
      );
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setSyncingAll(null);
    }
  };

  const togglePause = async () => {
    try {
      await api.setSyncPaused(!overview.paused);
      await onChanged([]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const pullOne = async (g: GameView, chk?: StatusReport) => {
    try {
      const o = await api.sync(g.key, "cloud", seenOf(chk));
      ui.toast(outcomeText(o, g.name), o.kind === "conflict" || o.kind === "changed" ? "warn" : "ok");
      await onChanged([g.key]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const uploadOne = async (g: GameView) => {
    try {
      const r = await api.uploadGame(g.key);
      if (r.check) await onChecks({ [g.key]: r.check });
      ui.toast(outcomeText(r.outcome, g.name), r.outcome.kind === "conflict" ? "warn" : "ok");
      await onChanged([g.key]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const importShared = async () => {
    if (!importKey) return;
    try {
      const id = await api.importSharedSave(importKey);
      if (!id) return;
      ui.toast(msg().saves.imported, "ok");
      await onChanged([importKey]);
      onOpen(importKey);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const restoreDeleted = async (entry: TrashEntry) => {
    try {
      await api.restoreDeletedSnapshot(entry.game.key, entry.item.snapshot.id);
      ui.toast(sc.restored, "ok");
      await loadTrash();
      await onChanged([entry.game.key]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const purgeDeleted = async (entry: TrashEntry) => {
    const ok = await ui.confirm({
      title: sc.purgeTrash,
      text: sc.purgeConfirm,
      confirm: sc.purgeTrash,
      danger: true,
      anchor: focusAnchor(),
    });
    if (!ok) return;
    try {
      await api.purgeDeletedSnapshot(entry.game.key, entry.item.snapshot.id);
      ui.toast(sc.purged, "ok");
      await loadTrash();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <div className="page sync-center">
      <header className="page-head">
        <div>
          <h1>{sc.title}</h1>
          <p className="muted">{sc.subtitle}</p>
        </div>
        <div className="head-actions">
          <Button
            kind="secondary"
            icon={overview.paused ? "play" : "clock"}
            onClick={togglePause}
            title={overview.paused ? sc.syncPaused : sc.syncActive}
          >
            {overview.paused ? sc.resumeSync : sc.pauseSync}
          </Button>
          <Button kind="secondary" icon="sync" onClick={onRefresh}>
            {t.library.refreshTitle}
          </Button>
          {overview.games.length > 0 && (
            <Button kind="primary" icon="upload" onClick={uploadEverything} disabled={syncingAll !== null}>
              {syncingAll !== null ? `${t.policy.syncAll} ${syncingAll}` : t.policy.syncAll}
            </Button>
          )}
        </div>
      </header>

      {overview.cloud.kind === "none" && (
        <div className="banner banner-info">
          <Icon name="cloud" />
          <span>{t.library.noCloud}</span>
          <Button small kind="primary" onClick={onSettings}>
            {t.library.connect}
          </Button>
        </div>
      )}

      <div className="sync-stats">
        <div className={`sync-stat${counts.conflict > 0 ? " warn" : ""}`}>
          <span className="muted small">{sc.statConflict}</span>
          <b>{counts.conflict}</b>
        </div>
        <div className={`sync-stat${counts.pull > 0 ? " info" : ""}`}>
          <span className="muted small">{sc.statPull}</span>
          <b>{counts.pull}</b>
        </div>
        <div className={`sync-stat${counts.upload > 0 ? " info" : ""}`}>
          <span className="muted small">{sc.statUpload}</span>
          <b>{counts.upload}</b>
        </div>
        <div className={`sync-stat${counts.health > 0 ? " warn" : ""}`}>
          <span className="muted small">{sc.statHealth}</span>
          <b>{counts.health}</b>
        </div>
      </div>

      <div className="tabs sync-tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "attention"} className={tab === "attention" ? "on" : ""} onClick={() => setTab("attention")}>
          <Icon name="activity" size={15} />
          {sc.tabAttention}
          <span className="tab-count">{queue.length}</span>
        </button>
        <button type="button" role="tab" aria-selected={tab === "migration"} className={tab === "migration" ? "on" : ""} onClick={() => setTab("migration")}>
          <Icon name="transfer" size={15} />
          {sc.tabMigration}
          <span className="tab-count">{families.length}</span>
        </button>
        <button type="button" role="tab" aria-selected={tab === "trash"} className={tab === "trash" ? "on" : ""} onClick={() => setTab("trash")}>
          <Icon name="trash" size={15} />
          {sc.tabTrash}
          {trash && <span className="tab-count">{trash.length}</span>}
        </button>
      </div>

      {tab === "attention" && (
        <div className="sync-pane" key="attention">
          {queue.length === 0 ? (
            <Empty icon="check-circle" title={sc.allSafeTitle}>
              <p className="muted">{sc.allSafeText}</p>
            </Empty>
          ) : (
            <div className="sync-list">
              {queue.map(({ game: g, check: chk, kind, label, tone }) => (
                <div key={g.key} className={`panel sync-row${kind === "conflict" ? " is-conflict" : ""}`}>
                  <button type="button" className="sync-game" onClick={() => onOpen(g.key)}>
                    <span className="sync-thumb">
                      <Cover name={g.name} cover={g.art.cover} />
                    </span>
                    <span className="sync-meta">
                      <b>{g.name}</b>
                      <span className="sync-sub">
                        <Pill tone={tone}>{label}</Pill>
                        {chk?.head?.deviceName ? (
                          <DeviceChip name={chk.head.deviceName} here={chk.head.deviceName === overview.deviceName} />
                        ) : g.lastSyncedDevice ? (
                          <DeviceChip name={g.lastSyncedDevice} here={g.lastSyncedDevice === overview.deviceName} />
                        ) : null}
                        <When at={chk?.head?.createdAt ?? g.lastSyncAt} />
                        {chk && <Stat icon="file">{bytes(chk.localSize)}</Stat>}
                      </span>
                    </span>
                  </button>
                  <div className="sync-acts">
                    {kind === "conflict" && (
                      <Button small kind="secondary" icon="transfer" onClick={() => onOpen(g.key)}>
                        {t.library.openGame}
                      </Button>
                    )}
                    {kind === "pull" && (
                      <>
                        <Button small kind="primary" icon="download" onClick={() => pullOne(g, chk)} disabled={!!checking[g.key]}>
                          {t.policy.take}
                        </Button>
                        <Button small kind="ghost" onClick={() => onOpen(g.key)}>
                          {t.library.openGame}
                        </Button>
                      </>
                    )}
                    {kind === "upload" && (
                      <Button small kind="primary" icon="upload" onClick={() => uploadOne(g)} disabled={!!checking[g.key]}>
                        {t.syncRule.upload}
                      </Button>
                    )}
                    {kind === "health" && (
                      <Button small kind="secondary" icon="settings" onClick={() => onOpen(g.key)}>
                        {t.game.tabConfig}
                      </Button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {tab === "migration" && (
        <div className="sync-pane" key="migration">
          <p className="muted small sync-intro">{sc.migrationHint}</p>
          {families.length === 0 ? (
            <Empty icon="transfer" title={sc.tabMigration}>
              <p className="muted">{sc.migrationEmpty}</p>
            </Empty>
          ) : (
            <div className="sync-list">
              {families.map((card) => {
                const localTarget = card.members.find((m) => !!m.game) ?? card.main;
                const otherSource = card.members.find((m) => m.key !== localTarget.key) ?? card.main;
                return (
                  <div key={card.key} className="panel sync-row">
                    <button type="button" className="sync-game" onClick={() => onOpen(card.key)}>
                      <span className="sync-thumb">
                        <Cover name={card.name} cover={(card.main.game ?? card.main.cloud)!.art.cover} />
                      </span>
                      <span className="sync-meta">
                        <b>{card.name}</b>
                        <span className="sync-sub">
                          {card.members.map((m) => (
                            <Badge key={m.key} tone={m.playable ? "info" : "muted"}>
                              {variantLabel(m)}
                            </Badge>
                          ))}
                        </span>
                      </span>
                    </button>
                    <div className="sync-acts">
                      <Button small kind="primary" icon="transfer" onClick={() => setMigrating({ fromKey: otherSource.key, targetKey: localTarget.key })}>
                        {sc.openMigrate}
                      </Button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {overview.games.length > 0 && (
            <section className="panel sync-import">
              <div className="panel-head">
                <Icon name="upload" />
                <h3>{sc.importCardTitle}</h3>
                <Hint text={sc.importCardHint} />
              </div>
              <div className="row">
                <select className="input select" value={importKey} onChange={(e) => setImportKey(e.target.value)} aria-label={sc.importPickGame}>
                  {overview.games.map((g) => (
                    <option key={g.key} value={g.key}>
                      {g.name}
                    </option>
                  ))}
                </select>
                <Button kind="secondary" icon="upload" onClick={importShared}>
                  {sc.importAction}
                </Button>
              </div>
            </section>
          )}
        </div>
      )}

      {tab === "trash" && (
        <div className="sync-pane" key="trash">
          <p className="muted small sync-intro">{sc.trashHint}</p>
          {trashLoading && !trash ? (
            <Skeleton count={3} />
          ) : !trash || trash.length === 0 ? (
            <Empty icon="trash" title={sc.tabTrash}>
              <p className="muted">{sc.trashEmpty}</p>
            </Empty>
          ) : (
            <div className="sync-list">
              {trash.map((entry) => (
                <div key={`${entry.game.key}-${entry.item.snapshot.id}`} className="panel sync-row">
                  <div className="sync-game static">
                    <span className="sync-thumb">
                      <Cover name={entry.game.name} cover={entry.game.art.cover} />
                    </span>
                    <span className="sync-meta">
                      <b>{entry.game.name}</b>
                      <span className="sync-sub">
                        <PlatformMark label={entry.item.snapshot.platform ?? "PC"} />
                        <When at={entry.item.snapshot.createdAt} />
                        <DeviceChip name={entry.item.snapshot.deviceName} here={entry.item.snapshot.deviceName === overview.deviceName} />
                        <Stat icon="file">{bytes(entry.item.snapshot.totalSize)}</Stat>
                      </span>
                    </span>
                  </div>
                  <div className="sync-acts">
                    <Button small kind="secondary" icon="restore" onClick={() => restoreDeleted(entry)}>
                      {sc.restoreTrash}
                    </Button>
                    <Button small kind="danger" icon="trash" onClick={() => purgeDeleted(entry)}>
                      {sc.purgeTrash}
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {migrating && (
        <MigrateDialog
          overview={overview}
          from={{ key: migrating.fromKey, snapshot: null }}
          target={migrating.targetKey}
          home={migrating.targetKey}
          onClose={() => setMigrating(null)}
          onDone={async (target) => {
            setMigrating(null);
            await onChanged([target]);
          }}
          onChanged={async () => {
            await onChanged([]);
          }}
        />
      )}
    </div>
  );
}
