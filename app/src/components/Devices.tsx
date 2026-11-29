// Devices: compact device bar (rename, remove retired devices, Switch LAN)
// + visual save sync topology map showing how each game's saves connect
// across your devices (shared cloud hub -> synced devices, plus detached
// independent branches & other versions for one-click bind/copy/migrate).
import { useCallback, useEffect, useMemo, useState } from "react";
import { api, DeviceInfo, errorText, LineList, NxStatus, Overview, SaveSources, SnapshotList, StatusReport } from "../api";
import { bytes, duration, outcomeText } from "../format";
import { useT } from "../i18n";
import { Cover } from "./Library";
import { LocalGames } from "./LocalGames";
import { MigrateDialog } from "./Migrate";
import { DeviceChip, kindOf, learnDeviceKinds, Pill, PlatformMark, Stat, When } from "./kit";
import { Alert, Badge, Button, Empty, focusAnchor, Hint, Icon, Menu, Skeleton, useUi } from "./ui";

function osName(os: string): string {
  const o = os.toLowerCase();
  if (o.startsWith("windows")) return "Windows";
  if (o.startsWith("linux")) return "Linux";
  if (o.startsWith("macos")) return "macOS";
  if (o.startsWith("switch")) return "Switch";
  return os.split(" ")[0] ?? os;
}

/** The device in front, kept while the app runs: back from a game's page, the same device is shown. */
let focusKept: string | null = null;

export function Devices({
  overview,
  checks,
  onOpen,
  onChanged,
  onOpenSwitchSettings,
}: {
  overview: Overview | null;
  checks?: Record<string, StatusReport>;
  onOpen?: (key: string) => void;
  onChanged?: (keys: string[]) => Promise<void>;
  onOpenSwitchSettings?: () => void;
}) {
  const t = useT();
  const dt = t.devices;
  const ui = useUi();

  const [devices, setDevices] = useState<DeviceInfo[] | null>(null);
  const [nx, setNx] = useState<NxStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** null = show visual Sync Map by game; device id = inspect that specific device. */
  const [focusDeviceId, setFocus] = useState<string | null>(focusKept);
  const setFocusDeviceId = (id: string | null) => {
    focusKept = id;
    setFocus(id);
  };
  const [gameKey, setGameKey] = useState<string>(() => overview?.games[0]?.key ?? "");

  const [lineList, setLineList] = useState<LineList | null>(null);
  const [snapList, setSnapList] = useState<SnapshotList | null>(null);
  const [sources, setSources] = useState<SaveSources | null>(null);
  const [loading, setLoading] = useState(false);
  const [migrating, setMigrating] = useState<{ fromKey: string; targetKey: string } | null>(null);

  const loadDevices = useCallback(async () => {
    if (!overview || overview.cloud.kind === "none") return;
    try {
      const list = await api.devices();
      setDevices(list);
      learnDeviceKinds(list);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
    api.nxStatus().then(setNx, () => setNx(null));
  }, [overview]);

  useEffect(() => {
    void loadDevices();
  }, [loadDevices]);

  // Default to a game with clear multi-device sync activity.
  useEffect(() => {
    if (!overview || overview.games.length === 0) return;
    if (gameKey && overview.games.some((g) => g.key === gameKey)) return;
    const preferred =
      overview.games.find((g) => g.key === "zelda-oot-longshot" || g.key === "celeste") ??
      overview.games.find((g) => checks?.[g.key]?.status === "conflict" || g.conflict) ??
      overview.games[0];
    if (preferred) setGameKey(preferred.key);
  }, [overview, gameKey, checks]);

  const loadMap = useCallback(async () => {
    if (!overview || overview.cloud.kind === "none" || !gameKey) return;
    setLoading(true);
    try {
      const [ll, sl, ss] = await Promise.all([
        api.lineMembers(gameKey).catch(() => null),
        api.snapshots(gameKey).catch(() => null),
        api.saveSources(gameKey).catch(() => null),
      ]);
      setLineList(ll);
      setSnapList(sl);
      setSources(ss);
    } finally {
      setLoading(false);
    }
  }, [overview, gameKey]);

  useEffect(() => {
    if (!focusDeviceId) void loadMap();
  }, [focusDeviceId, loadMap]);

  const hereLayout = devices?.find((d) => d.id === overview?.deviceId)?.layout ?? 0;
  const outdated = (d: DeviceInfo) => (d.layout ?? 0) < hereLayout;

  const selectedGame = overview?.games.find((g) => g.key === gameKey);
  const gameCheck = gameKey ? checks?.[gameKey] : undefined;
  const isConflict = gameCheck?.status === "conflict" || !!selectedGame?.conflict;
  const localUnsynced = gameCheck?.status === "localChanged" || gameCheck?.status === "notUploaded";

  const gameOf = useCallback(
    (key: string) => overview?.games.find((g) => g.key === key) ?? overview?.cloudOnly.find((g) => g.key === key),
    [overview],
  );

  // Build plain-language node list for devices connected to the shared cloud progress of `gameKey`.
  const headSnap = useMemo(() => {
    const snaps = snapList?.snapshots ?? [];
    return (snapList?.headId ? snaps.find((s) => s.id === snapList.headId) : undefined) ?? snaps[0] ?? null;
  }, [snapList]);

  const sharedLine = lineList?.lines.find((l) => l.shared);
  const sideLines = (lineList?.lines ?? []).filter((l) => !l.shared);
  const otherVersions = (sources?.sources ?? []).filter((s) => s.kind === "version" && s.key);

  const sharedNodes = useMemo(() => {
    if (!devices || !overview || !gameKey) return [];
    const seen = new Set<string>();
    const nodes: {
      id: string;
      name: string;
      kind: string;
      here: boolean;
      syncedAt: string | null;
      status: "ok" | "behind" | "conflict" | "upload";
      statusLabel: string;
    }[] = [];

    const addNode = (d: DeviceInfo, syncedId?: string, syncedAt?: string) => {
      seen.add(d.id);
      const here = d.id === overview.deviceId;
      let status: "ok" | "behind" | "conflict" | "upload" = "ok";
      let statusLabel = dt.upToDate;
      if (here && isConflict) {
        status = "conflict";
        statusLabel = dt.conflictState;
      } else if (here && localUnsynced) {
        status = "upload";
        statusLabel = dt.localUnsynced;
      } else if (headSnap && syncedId && syncedId !== headSnap.id) {
        status = "behind";
        statusLabel = dt.behindCloud;
      }
      nodes.push({
        id: d.id,
        name: d.name,
        kind: kindOf(d.name, d.os, d.kind),
        here,
        syncedAt: syncedAt ?? (here ? selectedGame?.lastSyncAt ?? null : d.lastSeen),
        status,
        statusLabel,
      });
    };

    for (const d of devices) {
      const inst = (d.installs ?? []).find((i) => i.game === gameKey && (!i.line || i.line === "main"));
      if (inst) addNode(d, inst.synced, inst.syncedAt);
    }
    // Include current PC if it follows shared line even before first install record syncs.
    const hereDev = devices.find((d) => d.id === overview.deviceId);
    if (hereDev && sharedLine?.current && !seen.has(hereDev.id)) {
      addNode(hereDev, snapList?.lastSyncedId ?? undefined, selectedGame?.lastSyncAt ?? undefined);
    }
    return nodes.sort((a, b) => Number(b.here) - Number(a.here));
  }, [devices, overview, gameKey, headSnap, isConflict, localUnsynced, selectedGame, sharedLine, snapList, dt]);

  // Actions ------------------------------------------------------------------
  const renameDevice = async (d: DeviceInfo) => {
    const next = await ui.prompt({
      title: dt.renameTitle,
      text: dt.renameHint,
      value: d.name,
      confirm: t.common.save,
    });
    if (!next || next.trim() === d.name) return;
    try {
      await api.renameDevice(d.id, next.trim());
      ui.toast(dt.renamed, "ok");
      await loadDevices();
      await onChanged?.([]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const removeDevice = async (d: DeviceInfo) => {
    const ok = await ui.confirm({
      title: dt.removeTitle(d.name),
      text: dt.removeText,
      confirm: dt.remove,
      danger: true,
      anchor: focusAnchor(),
    });
    if (!ok) return;
    try {
      await api.deleteDevice(d.id);
      ui.toast(dt.removed(d.name), "ok");
      if (focusDeviceId === d.id) setFocusDeviceId(null);
      await loadDevices();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const switchLine = async (choice: { kind: "shared" } | { kind: "independent"; name?: string } | { kind: "follow"; line: string }) => {
    if (!gameKey) return;
    try {
      const o = await api.useLine(gameKey, choice);
      ui.toast(outcomeText(o, selectedGame?.name) || dt.lineSwitched, "ok");
      await loadMap();
      await loadDevices();
      await onChanged?.([gameKey]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const createOwnBranch = async () => {
    const name = await ui.prompt({
      title: dt.bindOwnTitle,
      text: dt.bindOwnHint,
      placeholder: dt.bindOwnPlaceholder,
      confirm: dt.bindOwn,
    });
    if (name === null) return;
    await switchLine({ kind: "independent", name: name.trim() || undefined });
  };

  const takeBranchSave = async (line: string, snapshotId: string) => {
    if (!gameKey) return;
    try {
      const o = await api.takeSave(gameKey, line, snapshotId);
      ui.toast(outcomeText(o, selectedGame?.name), "ok");
      await loadMap();
      await onChanged?.([gameKey]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const uploadGameNow = async () => {
    if (!selectedGame) return;
    try {
      const r = await api.uploadGame(selectedGame.key);
      ui.toast(outcomeText(r.outcome, selectedGame.name), r.outcome.kind === "conflict" ? "warn" : "ok");
      await loadMap();
      await onChanged?.([selectedGame.key]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const focusedDevice = focusDeviceId ? (devices ?? []).find((d) => d.id === focusDeviceId) ?? null : null;
  const headMark = headSnap?.platform ? snapList?.platforms[headSnap.platform] : undefined;

  return (
    <div className="page devices-page">
      <header className="page-head">
        <div>
          <h1>{dt.title}</h1>
          <p className="muted">{dt.subtitle}</p>
        </div>
        {overview && overview.cloud.kind !== "none" && (
          <div className="head-actions">
            <Button small kind="secondary" icon="sync" onClick={() => Promise.all([loadDevices(), loadMap()])}>
              {t.library.refreshTitle}
            </Button>
          </div>
        )}
      </header>

      {overview?.cloud.kind === "none" ? (
        <>
          <Empty icon="cloud" title={dt.noCloud} />
          {/* No cloud, no other devices: the games of this PC can still be taken in. */}
          <section className="panel dev-inspect">
            <LocalGames overview={overview} checks={checks ?? {}} onOpen={(key) => onOpen?.(key)} onChanged={async (keys) => void (await onChanged?.(keys))} />
          </section>
        </>
      ) : error ? (
        <Alert tone="bad">{error}</Alert>
      ) : !devices ? (
        <Skeleton count={3} />
      ) : (
        <>
          {/* Compact Single-Strip Device Dock (fits above the fold!) */}
          <div className="dev-strip">
            <button
              type="button"
              className={`dev-pill${!focusDeviceId ? " active" : ""}`}
              onClick={() => setFocusDeviceId(null)}
            >
              <Icon name="git-branch" size={16} />
              <span className="dev-pill-body">
                <b>{dt.viewGraph}</b>
                <span className="muted small">{devices.length}</span>
              </span>
            </button>

            {devices.map((d) => {
              const mine = d.id === overview?.deviceId;
              const active = focusDeviceId === d.id;
              const needUpd = outdated(d);
              const count = new Set((d.installs ?? []).map((i) => i.game)).size;
              return (
                <div key={d.id} className={`dev-pill${active ? " active" : ""}${mine ? " mine" : ""}`}>
                  <button type="button" className="dev-pill-main" onClick={() => setFocusDeviceId(active ? null : d.id)}>
                    <Icon name={`dev-${kindOf(d.name, d.os, d.kind)}`} size={17} />
                    <span className="dev-pill-body">
                      <span className="dev-pill-name">
                        <b>{d.name}</b>
                        {mine && <span className="dev-tag">{dt.thisDevice}</span>}
                        {needUpd && <i className="dev-warn-dot" title={dt.outdatedHint} />}
                      </span>
                      <span className="muted small">
                        <When at={d.lastSeen} />
                        {count > 0 ? ` · ${dt.gamesCount(count)}` : ""}
                      </span>
                    </span>
                  </button>
                  <Menu
                    title={t.saves.more}
                    className="icon-btn dev-pill-more"
                    items={[
                      { label: dt.rename, icon: "edit", onClick: () => renameDevice(d) },
                      ...(!mine ? [{ label: dt.remove, icon: "trash", danger: true, onClick: () => removeDevice(d) }] : []),
                    ]}
                  />
                </div>
              );
            })}

            {nx && onOpenSwitchSettings && (
              <button type="button" className="dev-pill dev-pill-switch" onClick={onOpenSwitchSettings}>
                <Icon name="dev-switch" size={17} />
                <span className="dev-pill-body">
                  <b>{dt.switchSection}</b>
                  <span className="muted small">{nx.enabled ? dt.switchConnected(nx.devices.length) : dt.switchOff}</span>
                </span>
              </button>
            )}
          </div>

          {/* Mode A: Visual Save Sync Map (Default — intuitive cloud-to-device tree!) */}
          {!focusedDevice && (
            <section className="panel sync-map">
              {!overview || overview.games.length === 0 ? (
                <Empty icon="git-branch" title={dt.viewGraph}>
                  <p className="muted">{dt.noGraphGames}</p>
                </Empty>
              ) : (
                <>
                  <div className="map-head">
                    <div className="map-picker">
                      {selectedGame && (
                        <span className="map-cover">
                          <Cover name={selectedGame.name} cover={selectedGame.art.cover} />
                        </span>
                      )}
                      <select className="input select map-select" value={gameKey} onChange={(e) => setGameKey(e.target.value)} aria-label={dt.pickGame}>
                        {overview.games.map((g) => (
                          <option key={g.key} value={g.key}>
                            {g.name}
                          </option>
                        ))}
                      </select>
                      {selectedGame && onOpen && (
                        <Button small kind="ghost" onClick={() => onOpen(selectedGame.key)}>
                          {dt.openGame}
                        </Button>
                      )}
                    </div>
                    <div className="map-head-acts">
                      {sharedLine && !sharedLine.current ? (
                        <Button small kind="primary" icon="git-merge" onClick={() => switchLine({ kind: "shared" })}>
                          {dt.bindShared}
                        </Button>
                      ) : (
                        <Button small kind="secondary" icon="git-branch" onClick={createOwnBranch}>
                          {dt.bindOwn}
                        </Button>
                      )}
                    </div>
                  </div>

                  {loading && !snapList ? (
                    <Skeleton count={3} />
                  ) : (
                    <div className="map-body">
                      {/* Shared Cloud Hub Node */}
                      <div className="map-hub-wrap">
                        <div className={`map-hub${isConflict ? " warn" : ""}`}>
                          <span className="map-hub-icon">
                            <Icon name="cloud" size={20} />
                          </span>
                          <div className="map-hub-info">
                            <div className="map-hub-title">
                              <b>{dt.sharedLatest}</b>
                              {sharedLine?.current && <Badge tone="info">{dt.currentLine}</Badge>}
                            </div>
                            <div className="map-hub-meta">
                              {headSnap ? (
                                <>
                                  <PlatformMark mark={headMark} label={headMark ? undefined : (headSnap.platform ?? "PC")} />
                                  <When at={headSnap.createdAt} />
                                  <DeviceChip name={headSnap.deviceName} here={headSnap.deviceName === overview.deviceName} />
                                  {headSnap.playtime != null && headSnap.playtime > 0 && <Stat icon="clock">{duration(headSnap.playtime)}</Stat>}
                                  <Stat icon="file">{bytes(headSnap.totalSize)}</Stat>
                                </>
                              ) : (
                                <span className="muted small">{t.format.status.empty}</span>
                              )}
                            </div>
                          </div>
                          {isConflict && selectedGame && onOpen && (
                            <Button small kind="primary" icon="transfer" onClick={() => onOpen(selectedGame.key)}>
                              {dt.resolveConflict}
                            </Button>
                          )}
                          {!isConflict && localUnsynced && (
                            <Button small kind="primary" icon="upload" onClick={uploadGameNow}>
                              {dt.uploadNow}
                            </Button>
                          )}
                        </div>
                      </div>

                      {/* Visual Connector Trunk from Cloud Hub to Synced Devices */}
                      <div className="map-trunk" aria-hidden>
                        <div className="map-stem" />
                        {sharedNodes.length > 1 && <div className="map-bar" />}
                      </div>

                      {/* Connected Devices Row */}
                      {sharedNodes.length === 0 ? (
                        <p className="muted small map-empty">{dt.noSharedDevices}</p>
                      ) : (
                        <div className="map-nodes">
                          {sharedNodes.map((n) => (
                            <div key={n.id} className={`map-node status-${n.status}${n.here ? " here" : ""}`}>
                              <span className="map-node-stem" aria-hidden />
                              <div className="map-node-card">
                                <div className="map-node-top">
                                  <Icon name={`dev-${n.kind}`} size={18} />
                                  <b>{n.name}</b>
                                  {n.here && <Badge tone="info">{dt.thisDevice}</Badge>}
                                </div>
                                <div className="map-node-status">
                                  <Pill tone={n.status === "ok" ? "ok" : n.status === "upload" ? "info" : "warn"}>{n.statusLabel}</Pill>
                                  <When at={n.syncedAt} />
                                </div>
                              </div>
                            </div>
                          ))}
                        </div>
                      )}

                      {/* Detached Independent Branches & Other Platform Versions */}
                      {(sideLines.length > 0 || otherVersions.length > 0) && (
                        <div className="map-detached">
                          <div className="map-detached-head">
                            <span>{dt.detachedTitle}</span>
                            <Hint text={dt.detachedHint} />
                          </div>
                          <div className="map-detached-grid">
                            {sideLines.map((line) => {
                              const src = (sources?.sources ?? []).find((s) => s.line === line.id);
                              const latest = src?.snapshots[0];
                              return (
                                <div key={line.id} className="map-branch-card own">
                                  <div className="map-branch-top">
                                    <span className="vcs-branch-pill own">
                                      <Icon name="git-branch" size={12} />
                                      {line.name || dt.ownLine}
                                    </span>
                                    {line.current && <Badge tone="info">{dt.currentLine}</Badge>}
                                  </div>
                                  <div className="map-branch-meta">
                                    {line.devices.map((dn) => (
                                      <DeviceChip key={dn} name={dn} here={dn === overview.deviceName} />
                                    ))}
                                    {latest && (
                                      <>
                                        <When at={latest.createdAt} />
                                        <Stat icon="file">{bytes(latest.totalSize)}</Stat>
                                      </>
                                    )}
                                  </div>
                                  <div className="map-branch-acts">
                                    {!line.current && (
                                      <Button small kind="secondary" onClick={() => switchLine({ kind: "follow", line: line.id })}>
                                        {dt.bindFollow}
                                      </Button>
                                    )}
                                    {latest && src?.line && (
                                      <Button small kind="primary" icon="download" onClick={() => takeBranchSave(src.line!, latest.id)}>
                                        {dt.pullLatest}
                                      </Button>
                                    )}
                                  </div>
                                </div>
                              );
                            })}

                            {otherVersions.map((src) => {
                              const latest = src.snapshots[0];
                              return (
                                <div key={src.id} className="map-branch-card ver">
                                  <div className="map-branch-top">
                                    <span className="vcs-branch-pill ver">
                                      <Icon name="transfer" size={12} />
                                      {src.name}
                                    </span>
                                    <Badge tone="muted">{dt.otherVersion}</Badge>
                                  </div>
                                  <div className="map-branch-meta">
                                    {src.devices.map((dn) => (
                                      <DeviceChip key={dn} name={dn} here={dn === overview.deviceName} />
                                    ))}
                                    {latest && (
                                      <>
                                        <When at={latest.createdAt} />
                                        {latest.playtime != null && latest.playtime > 0 && <Stat icon="clock">{duration(latest.playtime)}</Stat>}
                                        <Stat icon="file">{bytes(latest.totalSize)}</Stat>
                                      </>
                                    )}
                                  </div>
                                  <div className="map-branch-acts">
                                    {src.take.kind !== "never" ? (
                                      <Button small kind="primary" icon="transfer" onClick={() => setMigrating({ fromKey: src.key!, targetKey: gameKey })}>
                                        {dt.migrateFrom}
                                      </Button>
                                    ) : (
                                      <span className="muted small">{src.take.reason}</span>
                                    )}
                                  </div>
                                </div>
                              );
                            })}
                          </div>
                        </div>
                      )}
                    </div>
                  )}
                </>
              )}
            </section>
          )}

          {/* Mode B: Focused Single-Device Inspector (when clicking any device in the top strip) */}
          {focusedDevice && (
            <section className="panel dev-inspect">
              <div className="dev-inspect-head">
                <div className="dev-inspect-title">
                  <span className="device-tile">
                    <Icon name={`dev-${kindOf(focusedDevice.name, focusedDevice.os, focusedDevice.kind)}`} size={24} />
                  </span>
                  <div>
                    <div className="device-title">
                      <b>{focusedDevice.name}</b>
                      {focusedDevice.id === overview?.deviceId && <Pill tone="info">{dt.thisDevice}</Pill>}
                      {outdated(focusedDevice) && (
                        <>
                          <Pill tone="warn">{dt.outdated}</Pill>
                          <Hint text={dt.outdatedHint} />
                        </>
                      )}
                    </div>
                    <div className="device-facts">
                      <Stat icon="clock" title={dt.lastSeen}>
                        <When at={focusedDevice.lastSeen} />
                      </Stat>
                      <span className="version-tag">v{focusedDevice.appVersion}</span>
                      <span className="device-os">{osName(focusedDevice.os)}</span>
                    </div>
                  </div>
                </div>
                <div className="row">
                  <Button small kind="secondary" icon="edit" onClick={() => renameDevice(focusedDevice)}>
                    {dt.rename}
                  </Button>
                  {focusedDevice.id !== overview?.deviceId && (
                    <Button small kind="danger" icon="trash" onClick={() => removeDevice(focusedDevice)}>
                      {dt.remove}
                    </Button>
                  )}
                </div>
              </div>

              {/* This PC: every game on it, and which ones Ludonimbus manages the saves of. */}
              {focusedDevice.id === overview?.deviceId && overview ? (
                <LocalGames overview={overview} checks={checks ?? {}} onOpen={(key) => onOpen?.(key)} onChanged={async (keys) => void (await onChanged?.(keys))} />
              ) : (focusedDevice.installs ?? []).length === 0 ? (
                <p className="muted small">{dt.noDeviceInstalls}</p>
              ) : (
                <div className="matrix-rows">
                  {(focusedDevice.installs ?? []).map((inst) => {
                    const isShared = !inst.line || inst.line === "main";
                    const item = gameOf(inst.game);
                    const localGame = overview?.games.find((g) => g.key === inst.game);
                    return (
                      <div key={`${focusedDevice.id}-${inst.game}-${inst.line}`} className="matrix-row">
                        <div className="matrix-game">
                          {item && (
                            <span className="sync-thumb">
                              <Cover name={item.name} cover={item.art.cover} />
                            </span>
                          )}
                          <div className="sync-meta">
                            <b>{item?.name ?? inst.game}</b>
                            <span className="sync-sub">
                              <span className={`vcs-branch-pill ${isShared ? "main" : "own"}`}>
                                <Icon name="git-branch" size={11} />
                                {isShared ? dt.sharedLine : dt.ownLine}
                              </span>
                              <When at={inst.syncedAt ?? null} />
                            </span>
                          </div>
                        </div>
                        <div className="matrix-acts">
                          {localGame && (
                            <Button
                              small
                              kind="secondary"
                              icon="git-branch"
                              onClick={() => {
                                setGameKey(localGame.key);
                                setFocusDeviceId(null);
                              }}
                            >
                              {dt.viewGraph}
                            </Button>
                          )}
                          {onOpen && (
                            <Button small kind="ghost" onClick={() => onOpen(inst.game)}>
                              {dt.openGame}
                            </Button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          )}
        </>
      )}

      {migrating && overview && (
        <MigrateDialog
          overview={overview}
          from={{ key: migrating.fromKey, snapshot: null }}
          target={migrating.targetKey}
          home={migrating.targetKey}
          onClose={() => setMigrating(null)}
          onDone={async (target) => {
            setMigrating(null);
            await loadMap();
            await onChanged?.([target]);
          }}
          onChanged={async () => {
            await loadDevices();
            await onChanged?.([]);
          }}
        />
      )}
    </div>
  );
}
