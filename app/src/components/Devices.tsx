// Devices & Save Branch Graph: manage every connected device (rename, remove
// retired records, Switch LAN status) and visualize/control per-game save
// branches like a version-control graph (shared trunk, independent branches,
// device HEAD pointers, conflict forks, bind/follow, and cross-device migration).
import { useCallback, useEffect, useMemo, useState } from "react";
import { api, DeviceInfo, errorText, LineList, NxStatus, Overview, SaveSources, SnapshotList, StatusReport } from "../api";
import { bytes, dateTime, duration, outcomeText } from "../format";
import { useT } from "../i18n";
import { MigrateDialog } from "./Migrate";
import { DeviceChip, kindOf, learnDeviceKinds, Pill, PlatformMark, Stat, When } from "./kit";
import { Alert, Badge, Button, Empty, focusAnchor, Hint, Icon, Skeleton, useUi } from "./ui";

function osName(os: string): string {
  const o = os.toLowerCase();
  if (o.startsWith("windows")) return "Windows";
  if (o.startsWith("linux")) return "Linux";
  if (o.startsWith("macos")) return "macOS";
  if (o.startsWith("switch")) return "Switch";
  return os.split(" ")[0] ?? os;
}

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
  const [selectedDevice, setSelectedDevice] = useState<string | null>(null);
  const [viewMode, setViewMode] = useState<"graph" | "matrix">("graph");
  const [gameKey, setGameKey] = useState<string>(() => overview?.games[0]?.key ?? "");

  // Branch graph data for the selected game.
  const [lineList, setLineList] = useState<LineList | null>(null);
  const [snapList, setSnapList] = useState<SnapshotList | null>(null);
  const [sources, setSources] = useState<SaveSources | null>(null);
  const [graphLoading, setGraphLoading] = useState(false);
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

  // Pick a rich default game (prefer one with multiple devices/branches or conflict).
  useEffect(() => {
    if (!overview || overview.games.length === 0) return;
    if (gameKey && overview.games.some((g) => g.key === gameKey)) return;
    const preferred =
      overview.games.find((g) => checks?.[g.key]?.status === "conflict" || g.conflict) ??
      overview.games.find((g) => g.key === "celeste" || g.key === "zelda-oot-longshot") ??
      overview.games[0];
    if (preferred) setGameKey(preferred.key);
  }, [overview, gameKey, checks]);

  const loadGraph = useCallback(async () => {
    if (!overview || overview.cloud.kind === "none" || !gameKey) return;
    setGraphLoading(true);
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
      setGraphLoading(false);
    }
  }, [overview, gameKey]);

  useEffect(() => {
    if (viewMode === "graph") void loadGraph();
  }, [viewMode, loadGraph]);

  const hereLayout = devices?.find((d) => d.id === overview?.deviceId)?.layout ?? 0;
  const outdated = (d: DeviceInfo) => (d.layout ?? 0) < hereLayout;

  const selectedGame = overview?.games.find((g) => g.key === gameKey);
  const gameCheck = gameKey ? checks?.[gameKey] : undefined;
  const isConflict = gameCheck?.status === "conflict" || !!selectedGame?.conflict;

  // Map snapshot ID -> devices pointing to that exact commit for the selected game.
  const pointersBySnap = useMemo(() => {
    const map = new Map<string, DeviceInfo[]>();
    if (!devices || !gameKey) return map;
    for (const d of devices) {
      const inst = (d.installs ?? []).find((i) => i.game === gameKey && (i.line === "main" || !i.line));
      if (inst?.synced) {
        const arr = map.get(inst.synced) ?? [];
        arr.push(d);
        map.set(inst.synced, arr);
      }
    }
    return map;
  }, [devices, gameKey]);

  const gameNameOf = useCallback(
    (key: string) =>
      overview?.games.find((g) => g.key === key)?.name ??
      overview?.cloudOnly.find((g) => g.key === key)?.name ??
      key,
    [overview],
  );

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
      if (selectedDevice === d.id) setSelectedDevice(null);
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
      await loadGraph();
      await loadDevices();
      await onChanged?.([gameKey]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const createOwnBranch = async () => {
    const name = await ui.prompt({
      title: dt.bindOwnTitle,
      text: dt.bindOwnTitle,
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
      await loadGraph();
      await onChanged?.([gameKey]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const filteredDevices = selectedDevice ? (devices ?? []).filter((d) => d.id === selectedDevice) : (devices ?? []);
  const sharedLine = lineList?.lines.find((l) => l.shared);
  const sideLines = (lineList?.lines ?? []).filter((l) => !l.shared);
  const otherSources = sources?.sources ?? [];
  const mainCommits = (snapList?.snapshots ?? []).slice(0, 6);

  return (
    <div className="page devices-page">
      <header className="page-head">
        <div>
          <h1>{dt.title}</h1>
          <p className="muted">{dt.subtitle}</p>
        </div>
        {overview && overview.cloud.kind !== "none" && (
          <div className="head-actions">
            <div className="seg seg-text">
              <button type="button" className={viewMode === "graph" ? "on" : ""} onClick={() => setViewMode("graph")}>
                <Icon name="git-branch" size={14} /> {dt.viewGraph}
              </button>
              <button type="button" className={viewMode === "matrix" ? "on" : ""} onClick={() => setViewMode("matrix")}>
                <Icon name="devices" size={14} /> {dt.viewMatrix}
              </button>
            </div>
            <Button small kind="secondary" icon="sync" onClick={() => Promise.all([loadDevices(), loadGraph()])}>
              {t.library.refreshTitle}
            </Button>
          </div>
        )}
      </header>

      {overview?.cloud.kind === "none" ? (
        <Empty icon="cloud" title={dt.noCloud} />
      ) : error ? (
        <Alert tone="bad">{error}</Alert>
      ) : !devices ? (
        <Skeleton count={3} />
      ) : (
        <>
          {/* Device Fleet Cards with inline Rename & Remove */}
          <div className="fleet-grid">
            {devices.map((d) => {
              const mine = d.id === overview?.deviceId;
              const active = selectedDevice === d.id;
              const gameCount = new Set((d.installs ?? []).map((i) => i.game)).size;
              return (
                <div
                  key={d.id}
                  className={`panel fleet-card${mine ? " mine" : ""}${active ? " selected" : ""}`}
                  onClick={() => setSelectedDevice(active ? null : d.id)}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      setSelectedDevice(active ? null : d.id);
                    }
                  }}
                >
                  <div className="fleet-top">
                    <span className="device-tile">
                      <Icon name={`dev-${kindOf(d.name, d.os, d.kind)}`} size={24} />
                    </span>
                    <div className="fleet-head">
                      <div className="device-title">
                        <b>{d.name}</b>
                        {mine && <Pill tone="info">{dt.thisDevice}</Pill>}
                        {outdated(d) && (
                          <>
                            <Pill tone="warn">{dt.outdated}</Pill>
                            <Hint text={dt.outdatedHint} />
                          </>
                        )}
                      </div>
                      <div className="device-facts">
                        <Stat icon="clock" title={dt.lastSeen}>
                          <When at={d.lastSeen} />
                        </Stat>
                        {gameCount > 0 && (
                          <Stat icon="library" title={dt.gamesTitle}>
                            {gameCount}
                          </Stat>
                        )}
                        <span className="version-tag">v{d.appVersion}</span>
                        <span className="device-os">{osName(d.os)}</span>
                      </div>
                    </div>
                    <div className="fleet-actions" onClick={(e) => e.stopPropagation()}>
                      <button type="button" className="icon-btn" title={dt.rename} aria-label={dt.rename} onClick={() => renameDevice(d)}>
                        <Icon name="edit" size={14} />
                      </button>
                      {!mine && (
                        <button type="button" className="icon-btn" title={dt.remove} aria-label={dt.remove} onClick={() => removeDevice(d)}>
                          <Icon name="trash" size={14} />
                        </button>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}

            {/* Compact Switch LAN Terminal Status Card */}
            {nx && (
              <div className="panel fleet-card switch-card">
                <div className="fleet-top">
                  <span className="device-tile">
                    <Icon name="dev-switch" size={24} />
                  </span>
                  <div className="fleet-head">
                    <div className="device-title">
                      <b>{dt.switchSection}</b>
                      <Pill tone={nx.enabled ? "ok" : "muted"}>{nx.enabled ? dt.switchConnected(nx.devices.length) : dt.switchOff}</Pill>
                    </div>
                    <div className="device-facts">
                      {nx.devices.length > 0 ? (
                        <span className="muted small">{nx.devices.map((s) => s.name).join(" · ")}</span>
                      ) : (
                        <span className="muted small">{nx.running ? `LAN :${nx.port}` : dt.switchOff}</span>
                      )}
                    </div>
                  </div>
                  {onOpenSwitchSettings && (
                    <div className="fleet-actions">
                      <Button small kind="secondary" onClick={onOpenSwitchSettings}>
                        {dt.manageSwitch}
                      </Button>
                    </div>
                  )}
                </div>
              </div>
            )}
          </div>

          {/* Version-Control Branch Graph View */}
          {viewMode === "graph" && (
            <section className="panel vcs-stage">
              {!overview || overview.games.length === 0 ? (
                <Empty icon="git-branch" title={dt.viewGraph}>
                  <p className="muted">{dt.noGraphGames}</p>
                </Empty>
              ) : (
                <>
                  <div className="vcs-toolbar">
                    <div className="vcs-picker">
                      <Icon name="git-branch" size={16} />
                      <select className="input select vcs-game-select" value={gameKey} onChange={(e) => setGameKey(e.target.value)} aria-label={dt.pickGame}>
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
                    <div className="vcs-actions">
                      {sharedLine && !sharedLine.current && (
                        <Button small kind="primary" icon="git-merge" onClick={() => switchLine({ kind: "shared" })}>
                          {dt.bindShared}
                        </Button>
                      )}
                      <Button small kind="secondary" icon="git-branch" onClick={createOwnBranch}>
                        {dt.bindOwn}
                      </Button>
                    </div>
                  </div>

                  {graphLoading && !snapList ? (
                    <Skeleton count={4} />
                  ) : (
                    <div className="vcs-columns">
                      {/* Main Shared Trunk Graph */}
                      <div className="vcs-trunk">
                        <div className="vcs-lane-head">
                          <span className="vcs-branch-pill main">
                            <Icon name="git-branch" size={13} />
                            {dt.sharedLine}
                          </span>
                          {sharedLine?.current && <Badge tone="info">{dt.currentLine}</Badge>}
                          <span className="muted small">
                            {(sharedLine?.devices ?? []).join(" · ")}
                          </span>
                        </div>

                        {isConflict && (
                          <div className="vcs-fork-alert">
                            <span className="vcs-rail-col">
                              <span className="vcs-node warn" />
                              <span className="vcs-line warn" />
                            </span>
                            <div className="vcs-commit-card warn">
                              <div className="vcs-commit-top">
                                <b>{dt.conflictBranch}</b>
                                {selectedGame && onOpen && (
                                  <Button small kind="secondary" icon="transfer" onClick={() => onOpen(selectedGame.key)}>
                                    {dt.resolveConflict}
                                  </Button>
                                )}
                              </div>
                              <div className="vcs-commit-sub">
                                <DeviceChip name={overview.deviceName} kind={overview.deviceKind} here />
                                {gameCheck?.head && (
                                  <>
                                    <span className="muted">⇄</span>
                                    <DeviceChip name={gameCheck.head.deviceName} />
                                    <When at={gameCheck.head.createdAt} />
                                  </>
                                )}
                              </div>
                            </div>
                          </div>
                        )}

                        <div className="vcs-commits">
                          {mainCommits.length === 0 ? (
                            <p className="muted small">{t.format.status.empty}</p>
                          ) : (
                            mainCommits.map((snap, idx) => {
                              const isHead = snapList?.headId === snap.id || idx === 0;
                              const isHere = snapList?.lastSyncedId === snap.id;
                              const pointers = pointersBySnap.get(snap.id) ?? [];
                              const mark = snap.platform ? snapList?.platforms[snap.platform] : undefined;
                              const highlighted = selectedDevice && pointers.some((p) => p.id === selectedDevice);
                              return (
                                <div key={snap.id} className={`vcs-row${highlighted ? " focused" : ""}`}>
                                  <span className="vcs-rail-col" aria-hidden>
                                    <span className={`vcs-node${isHead ? " head" : isHere ? " here" : ""}`} />
                                    {idx < mainCommits.length - 1 && <span className="vcs-line" />}
                                  </span>
                                  <div className={`vcs-commit-card${isHead ? " head" : ""}`}>
                                    <div className="vcs-commit-top">
                                      <span className="vcs-commit-title">
                                        {snap.comment ? <b>{snap.comment}</b> : <When at={snap.createdAt} />}
                                        {snap.comment && <When at={snap.createdAt} />}
                                        {isHead && <Badge tone="info">{dt.head}</Badge>}
                                        {snap.locked && <Icon name="star" size={13} />}
                                        <code className="vcs-hash">{snap.id.slice(0, 8)}</code>
                                      </span>
                                      <span className="vcs-pointers">
                                        {pointers.map((d) => (
                                          <span key={d.id} className={`vcs-ptr${d.id === overview.deviceId ? " here" : ""}`}>
                                            <Icon name={`dev-${kindOf(d.name, d.os, d.kind)}`} size={12} />
                                            {d.name}
                                          </span>
                                        ))}
                                      </span>
                                    </div>
                                    <div className="vcs-commit-sub">
                                      <PlatformMark mark={mark} label={mark ? undefined : (snap.platform ?? "PC")} />
                                      <DeviceChip name={snap.deviceName} here={snap.deviceName === overview.deviceName} />
                                      <span className="muted small">{dateTime(snap.createdAt)}</span>
                                      {snap.playtime != null && snap.playtime > 0 && <Stat icon="clock">{duration(snap.playtime)}</Stat>}
                                      <Stat icon="file">{bytes(snap.totalSize)}</Stat>
                                    </div>
                                  </div>
                                </div>
                              );
                            })
                          )}
                        </div>
                      </div>

                      {/* Side Branches & Other Versions */}
                      <div className="vcs-sides">
                        {sideLines.map((line) => {
                          const src = otherSources.find((s) => s.line === line.id);
                          const latest = src?.snapshots[0];
                          return (
                            <div key={line.id} className="vcs-side-card branch-own">
                              <div className="vcs-lane-head">
                                <span className="vcs-branch-pill own">
                                  <Icon name="git-branch" size={13} />
                                  {line.name || dt.ownLine}
                                </span>
                                {line.current && <Badge tone="info">{dt.currentLine}</Badge>}
                              </div>
                              <div className="vcs-side-meta">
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
                              <div className="vcs-side-acts">
                                {!line.current && (
                                  <Button small kind="secondary" icon="git-branch" onClick={() => switchLine({ kind: "follow", line: line.id })}>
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

                        {otherSources
                          .filter((s) => s.kind === "version" && s.key)
                          .map((src) => {
                            const latest = src.snapshots[0];
                            return (
                              <div key={src.id} className="vcs-side-card branch-ver">
                                <div className="vcs-lane-head">
                                  <span className="vcs-branch-pill ver">
                                    <Icon name="transfer" size={13} />
                                    {src.name}
                                  </span>
                                  <Badge tone="muted">{dt.otherVersion}</Badge>
                                </div>
                                <div className="vcs-side-meta">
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
                                <div className="vcs-side-acts">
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
                </>
              )}
            </section>
          )}

          {/* By-Device Matrix View */}
          {viewMode === "matrix" && (
            <div className="matrix-list">
              {selectedDevice && (
                <div className="matrix-filter-bar">
                  <Button small kind="ghost" icon="back" onClick={() => setSelectedDevice(null)}>
                    {dt.allDevices}
                  </Button>
                </div>
              )}
              {filteredDevices.map((d) => {
                const installs = d.installs ?? [];
                return (
                  <section key={d.id} className="panel matrix-dev">
                    <div className="panel-head">
                      <Icon name={`dev-${kindOf(d.name, d.os, d.kind)}`} />
                      <h3>{d.name}</h3>
                      {d.id === overview?.deviceId && <Pill tone="info">{dt.thisDevice}</Pill>}
                      <span className="muted small">{osName(d.os)} · v{d.appVersion}</span>
                    </div>
                    {installs.length === 0 ? (
                      <p className="muted small">{dt.noDeviceInstalls}</p>
                    ) : (
                      <div className="matrix-rows">
                        {installs.map((inst) => {
                          const isShared = !inst.line || inst.line === "main";
                          const localGame = overview?.games.find((g) => g.key === inst.game);
                          return (
                            <div key={`${d.id}-${inst.game}-${inst.line}`} className="matrix-row">
                              <div className="matrix-game">
                                <b>{gameNameOf(inst.game)}</b>
                                <span className={`vcs-branch-pill ${isShared ? "main" : "own"}`}>
                                  <Icon name="git-branch" size={11} />
                                  {isShared ? dt.sharedLine : inst.line}
                                </span>
                                {inst.synced && <code className="vcs-hash">{inst.synced.slice(0, 8)}</code>}
                              </div>
                              <div className="matrix-facts">
                                <When at={inst.syncedAt ?? null} />
                              </div>
                              <div className="matrix-acts">
                                {localGame && (
                                  <Button
                                    small
                                    kind="secondary"
                                    icon="git-branch"
                                    onClick={() => {
                                      setGameKey(localGame.key);
                                      setViewMode("graph");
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
                );
              })}
            </div>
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
            await loadGraph();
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
