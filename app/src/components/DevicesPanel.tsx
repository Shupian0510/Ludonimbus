// Settings → 设备 (docs/ui-design.md, section 3): the devices on this cloud,
// this one first. Each says when it was last seen and how many games it
// has (its list of games: in its library, and installed but not added);
// any can be renamed, the others removed (only their card in the
// cloud: their saves and history stay). Which devices share a game's
// progress is on that game's page (its version bar).
import { useCallback, useEffect, useState } from "react";
import { api, type DeviceGames, type DeviceInfo, errorText } from "../api";
import { msg, useT } from "../i18n";
import { kindOf, learnDeviceKinds, When } from "./kit";
import { Alert, Empty, focusAnchor, Icon, Menu, Skeleton, useUi } from "./ui";

export function DevicesPanel({ hasCloud, deviceId, onChanged }: { hasCloud: boolean; deviceId: string; onChanged: () => Promise<void> }) {
  const t = useT();
  const d = t.devices;
  const ui = useUi();
  const [devices, setDevices] = useState<DeviceInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // How many games each device has, from its list of games (devices on an older version have none).
  const [games, setGames] = useState<Map<string, DeviceGames>>(new Map());

  const load = useCallback(async () => {
    if (!hasCloud) return;
    try {
      const list = await api.devices();
      learnDeviceKinds(list);
      setDevices([...list].sort((a, b) => Number(b.id === deviceId) - Number(a.id === deviceId) || b.lastSeen.localeCompare(a.lastSeen)));
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
    api.deviceGames().then(
      (g) => setGames(new Map(g.map((x) => [x.id, x]))),
      () => undefined,
    );
  }, [hasCloud, deviceId]);

  useEffect(() => {
    void load();
  }, [load]);

  const rename = async (x: DeviceInfo) => {
    const next = await ui.prompt({ title: d.renameTitle, text: d.renameHint, value: x.name, confirm: t.common.save });
    if (!next || next.trim() === x.name) return;
    try {
      await api.renameDevice(x.id, next.trim());
      ui.toast(msg().devices.renamed, "ok");
      await load();
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const remove = async (x: DeviceInfo) => {
    const ok = await ui.confirm({ title: d.removeTitle(x.name), text: d.removeText, confirm: d.remove, danger: true, anchor: focusAnchor() });
    if (!ok) return;
    try {
      await api.deleteDevice(x.id);
      ui.toast(msg().devices.removed(x.name), "ok");
      await load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  if (!hasCloud) return <Empty icon="cloud" title={d.noCloud} />;
  if (error) return <Alert tone="bad">{error}</Alert>;
  if (!devices) return <Skeleton count={3} />;
  // A device on an older Ludonimbus can't read what newer ones store.
  const hereLayout = devices.find((x) => x.id === deviceId)?.layout ?? 0;
  return (
    <div className="dev-list">
      {devices.map((x) => {
        const mine = x.id === deviceId;
        // Its list of games when it wrote one; else the games it syncs.
        const has = games.get(x.id);
        const count = has?.added ?? new Set((x.installs ?? []).map((i) => i.game)).size;
        return (
          <div key={x.id} className={`dev-row${mine ? " mine" : ""}`}>
            <span className="dev-row-icon" aria-hidden>
              <Icon name={`dev-${kindOf(x.name, x.os, x.kind)}`} size={18} />
            </span>
            <span className="dev-row-text">
              <span className="dev-row-name">
                <b>{x.name}</b>
                {mine && <span className="dev-tag">{d.thisDevice}</span>}
                {(x.layout ?? 0) < hereLayout && (
                  <span className="dev-outdated" title={d.outdatedHint}>
                    <Icon name="warn" size={13} />
                    {d.outdated}
                  </span>
                )}
              </span>
              <span className="muted small">
                <When at={x.lastSeen} />
                {count > 0 && <span> · {d.gamesCount(count)}</span>}
                {!!has?.installed && <span title={d.installedHint}> · {d.installedCount(has.installed)}</span>}
              </span>
            </span>
            <Menu
              title={t.saves.more}
              className="icon-btn"
              items={[
                { label: d.rename, icon: "edit", onClick: () => rename(x) },
                ...(mine ? [] : [{ label: d.remove, icon: "trash", danger: true, onClick: () => remove(x) }]),
              ]}
            />
          </div>
        );
      })}
    </div>
  );
}
