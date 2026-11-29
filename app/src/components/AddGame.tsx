import { useEffect, useMemo, useRef, useState } from "react";
import "../addGame.css";
import { api, CloudGame, errorText, Found, Overview, ShortcutView, SteamAccount } from "../api";
import { bytes } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { scene, SCENE_ADD, sceneIs } from "../scene";
import { Group, groupOf, onPlatform, Scan, ScanAside, steamable, SteamOffer, useScan, useSelection } from "./addScan";
import { Manual } from "./AddManual";
import { PlatformGames, PlatformTag } from "./PlatformGames";
import { Stat } from "./kit";
import { RowIcon } from "./SteamGames";
import { Badge, Button, Empty, Hint, Icon, Modal, Spinner, useUi } from "./ui";

const BIG_SAVES = 200 * 1024 * 1024;

/**
 * What "Add game" is for, tab by tab: the games the game platforms installed
 * (Steam, Xbox, Epic…), picked from a list; folders scanned for the rest
 * (third-party PC games, emulators and their games, recomps); a game added
 * by hand; a game the cloud already has.
 */
type Tab = "platforms" | "scan" | "manual" | "cloud";

export function AddGame({
  overview,
  onClose,
  onAdded,
  onChanged,
}: {
  overview: Overview;
  onClose: () => void;
  /** One game added: close and open it. */
  onAdded: (key: string) => void;
  /** Games added from the scan list, which stays open. */
  onChanged: (keys: string[]) => void | Promise<void>;
}) {
  const t = useT();
  const a = t.addGame;
  const [tab, setTab] = useState<Tab>(SCENE_ADD[scene() ?? ""] ?? "platforms");
  const scan = useScan(onChanged, overview);
  const { start } = scan;
  useEffect(() => {
    if (tab === "platforms" || tab === "scan") start();
  }, [tab, start]);
  const tabs: Array<[Tab, string, string]> = [
    ["platforms", "library", a.tabPlatforms],
    ["scan", "folder", a.tabScan],
    ["manual", "edit", a.tabManual],
    ["cloud", "cloud", a.tabCloud],
  ];
  return (
    <Modal title={t.library.add} onClose={onClose} wide>
      <div className="tabs tabs-tight">
        {tabs.map(([id, icon, label]) => (
          <button key={id} className={tab === id ? "on" : ""} onClick={() => setTab(id)}>
            <Icon name={icon} size={16} /> {label}
          </button>
        ))}
        {/* What the tab in front is for. */}
        <Hint text={{ platforms: a.platformsIntro, scan: a.scanIntro, cloud: a.cloudIntro, manual: a.manualIntro }[tab]} />
      </div>
      {(tab === "platforms" || tab === "scan") && scan.aside ? (
        <ScanAside scan={scan} />
      ) : (
        <>
          {tab === "platforms" && <PlatformGames scan={scan} overview={overview} onOpen={onAdded} onScan={() => setTab("scan")} />}
          {tab === "scan" && <ScanLocal scan={scan} onOpen={onAdded} onPlatforms={() => setTab("platforms")} />}
        </>
      )}
      {tab === "manual" && <Manual overview={overview} onAdded={onAdded} onChanged={onChanged} />}
      {tab === "cloud" && <FromCloud overview={overview} onAdded={onAdded} />}
    </Modal>
  );
}

export function useAccounts() {
  const [accounts, setAccounts] = useState<SteamAccount[]>([]);
  const [account, setAccount] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.steamAccounts().then(
      (r) => {
        setAccounts(r.accounts);
        setAccount(r.selected);
        if (!r.root) setError(msg().addToSteam.noSteam);
      },
      (e) => setError(errorText(e)),
    );
  }, []);
  return { accounts, account, setAccount, error };
}

export function AccountPicker({ accounts, account, setAccount }: { accounts: SteamAccount[]; account: string | null; setAccount: (a: string) => void }) {
  const t = useT();
  if (accounts.length < 2) return null;
  return (
    <select className="input select" value={account ?? ""} onChange={(e) => setAccount(e.target.value)}>
      {accounts.map((a) => (
        <option key={a.id} value={a.id}>
          {a.persona ?? a.accountName ?? a.id}{t.settings.shortcutCount(a.shortcutCount)}
        </option>
      ))}
    </select>
  );
}

function FromCloud({ overview, onAdded }: { overview: Overview; onAdded: (key: string) => void }) {
  const ui = useUi();
  const t = useT();
  const a = t.addGame;
  const [games, setGames] = useState<CloudGame[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [linking, setLinking] = useState<CloudGame | null>(null);
  const { accounts, account, setAccount } = useAccounts();
  const [shortcuts, setShortcuts] = useState<ShortcutView[]>([]);

  useEffect(() => {
    if (overview.cloud.kind === "none") return;
    api.cloudGames().then(setGames, (e) => setError(errorText(e)));
  }, [overview.cloud.kind]);

  useEffect(() => {
    if (account) api.steamShortcuts(account).then(setShortcuts, () => setShortcuts([]));
  }, [account]);

  if (overview.cloud.kind === "none") return <div className="banner banner-info">{a.connectFirst}</div>;
  if (error) return <div className="banner banner-bad">{error}</div>;
  if (!games) {
    return (
      <div className="center pad">
        <Spinner />
      </div>
    );
  }
  if (games.length === 0) {
    return (
      <Empty icon="cloud" title={a.cloudNoneTitle}>
        <p className="muted">{a.cloudNoneText}</p>
      </Empty>
    );
  }

  const link = async (cg: CloudGame, s: ShortcutView | null) => {
    try {
      let exe: string | null = null;
      if (!s) {
        exe = await api.pickExe();
        if (!exe) return;
      }
      const key = await api.addFromCloud(cg.key, s?.account ?? null, s?.appid ?? null, exe);
      ui.toast(msg().addGame.linked(cg.name));
      onAdded(key);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  if (linking) {
    const free = shortcuts.filter((s) => !s.addedKey && !s.wrappedKey);
    return (
      <div className="add-list">
        <button className="link" onClick={() => setLinking(null)}>
          {a.back}
        </button>
        <div className="row space">
          <p>{a.linkWhich(linking.name)}</p>
          <AccountPicker accounts={accounts} account={account} setAccount={setAccount} />
        </div>
        {free.map((s) => (
          <div key={s.appid} className="add-item">
            {s.cover ? <img className="add-cover" src={s.cover} alt="" /> : <div className="add-cover fallback">{s.suggestedName.slice(0, 1)}</div>}
            <div className="add-info">
              <b>{s.suggestedName}</b>
              <code className="path small">{s.exe}</code>
            </div>
            <Button kind="primary" onClick={() => link(linking, s)}>
              {a.link}
            </Button>
          </div>
        ))}
        <div className="row">
          <Button icon="folder" onClick={() => link(linking, null)}>
            {a.notInSteam}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="add-list">
      {games.map((g) => (
        <div key={g.key} className="add-item">
          <div className="add-cover fallback">{g.name.slice(0, 1)}</div>
          <div className="add-info">
            <b>{g.name}</b>
            <span className="muted small">{g.adapter ? a.builtinRule(g.adapter) : g.saves.join(", ")}</span>
          </div>
          <Button kind="primary" onClick={() => setLinking(g)}>
            {a.linkHere}
          </Button>
        </div>
      ))}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Scan folders: third-party PC games, emulators and their games, recomps

function ScanLocal({ scan, onOpen, onPlatforms }: { scan: Scan; onOpen: (key: string) => void; onPlatforms: () => void }) {
  const t = useT();
  const a = t.addGame;
  const { quick, ludusavi, library } = scan;
  const [filter, setFilter] = useState("");
  const { selected, setSelected, toggle, allOf, selectAll } = useSelection();

  const items = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return scan.all
      .filter((f) => !onPlatform(f))
      .filter((f) => !q || f.name.toLowerCase().includes(q))
      .sort((x, y) => x.name.localeCompare(y.name, currentLang()));
  }, [scan.all, filter]);
  const platformGames = useMemo(() => scan.all.filter((f) => onPlatform(f)).length, [scan.all]);

  const groups = useMemo(() => {
    const g: Record<Group, Found[]> = { ready: [], needs: [], cloud: [], registry: [], added: [], steam: [], leftover: [] };
    for (const f of items) g[groupOf(f, library)].push(f);
    return g;
  }, [items, library]);

  // Browser preview (docs screenshots): open the save finder / "Add to Steam" once the list is there.
  const sceneOpened = useRef(false);
  const { setFinder, setToSteam } = scan;
  useEffect(() => {
    if (sceneOpened.current || !quick || !ludusavi) return;
    if (sceneIs("save-finder")) {
      const f = items.find((x) => groupOf(x, library) === "needs");
      if (f) setFinder(f);
    } else if (sceneIs("add-to-steam")) {
      setToSteam(items.filter(steamable).slice(0, 3).map((f) => ({ key: f.id, name: f.name })));
    } else return;
    sceneOpened.current = true;
  }, [quick, ludusavi, items, library, setFinder, setToSteam]);

  const addSelected = async () => {
    const list = scan.all.filter((f) => selected.has(f.id));
    setSelected(new Set());
    await scan.add(list);
  };

  const row = (f: Found, kind: "check" | "finder" | "added" | "none", group?: Group) => (
    <div key={f.id} className={`add-item compact${selected.has(f.id) ? " picked" : ""}`}>
      {kind === "check" && <input type="checkbox" checked={selected.has(f.id)} onChange={() => toggle(f.id)} />}
      {group === "leftover" && <RowIcon src={f.icon} name={f.name} size={28} />}
      <div className="add-info" onClick={() => kind === "check" && toggle(f.id)}>
        <div className="row">
          <b>{f.name}</b>
          {group === "leftover" ? <PlatformTag platform={f.platform ?? null} notInstalled /> : <Badge tone="muted">{a.source[f.source]}</Badge>}
          {f.adapterName && <Badge tone="ok">{a.recognized(f.adapterName)}</Badge>}
          {!f.adapterName && f.ludusaviTitle && group !== "leftover" && <Badge tone="info">{a.ludusaviKnows}</Badge>}
          {f.source === "ludusavi" && f.installStore && f.exe && <Badge tone="ok">{a.foundLocation(a.store[f.installStore] ?? f.installStore)}</Badge>}
          {f.saveBytes > BIG_SAVES && <Badge tone="warn">{a.bigSaves}</Badge>}
        </div>
        {f.exe && <code className="path small">{f.exe}</code>}
        {f.saveFiles > 0 && (
          <span className="add-facts">
            <Stat icon="file" title={a.localSaves(f.saveFiles)}>
              {t.library.files(f.saveFiles)}
            </Stat>
            <span className="stat">{bytes(f.saveBytes)}</span>
            {f.saveSample[0] && <code className="sample">{f.saveSample[0]}</code>}
          </span>
        )}
        {kind === "check" && f.source === "ludusavi" && !f.exe && group !== "leftover" && <span className="muted small">{a.noProgram}</span>}
        {group === "cloud" && <span className="muted small">{a.steamCloudFolder}</span>}
      </div>
      {kind === "finder" && (
        <Button small icon="search" onClick={() => setFinder(f)}>
          {a.pickSaves}
        </Button>
      )}
      {kind === "added" && f.addedKey && (
        <Button small onClick={() => onOpen(f.addedKey!)}>
          {a.view}
        </Button>
      )}
    </div>
  );

  // Emulator games by emulator (its icon, how many); the rest as one group.
  const plainReady = groups.ready.filter((f) => !f.emulator);
  const byEmulator = new Map<string, Found[]>();
  for (const f of groups.ready.filter((x) => x.emulator)) byEmulator.set(f.emulator!, [...(byEmulator.get(f.emulator!) ?? []), f]);
  const found = items.length;

  return (
    <div className="add-list scan">
      <div className="row">
        <Button small icon="folder" onClick={scan.scanFolder}>
          {a.scanFolder}
        </Button>
        {platformGames > 0 && (
          <button className="link small ag-to-platforms" onClick={onPlatforms}>
            <Icon name="library" size={14} /> {a.toPlatforms}
          </button>
        )}
      </div>

      <SteamOffer scan={scan} />

      {scan.scanning && (
        <div className="scan-progress">
          <span className="spinner" /> {a.scanning}
        </div>
      )}
      {scan.error && (
        <div className="banner banner-bad">
          {a.scanFailed(scan.error)}
          <Button small onClick={scan.rescan}>
            {t.common.retry}
          </Button>
        </div>
      )}

      {!quick ? (
        <div className="center pad">
          <Spinner />
        </div>
      ) : found <= 0 && !scan.scanning && !filter ? (
        <Empty icon="search" title={a.noneTitle}>
          <p className="muted">{a.noneText}</p>
        </Empty>
      ) : (
        <>
          {found > 8 && <input className="input" placeholder={a.filter} value={filter} onChange={(e) => setFilter(e.target.value)} />}

          {plainReady.length > 0 && (
            <section className="scan-group">
              <div className="row space">
                <h4>
                  {a.groupReady(plainReady.length)} <Hint text={a.groupReadyHint} />
                </h4>
                <button className="link small" onClick={() => selectAll(plainReady)}>
                  {allOf(plainReady) ? a.selectNone : a.selectAll}
                </button>
              </div>
              {plainReady.map((f) => row(f, "check"))}
            </section>
          )}

          {[...byEmulator.entries()].map(([emu, list]) => (
            <section key={emu} className="scan-group">
              <div className="row space">
                <h4 className="emu-group-head">
                  <EmuLogo src={list.find((f) => f.logo)?.logo ?? null} name={emu} />
                  {emu}
                  <span className="chip-count">{list.length}</span>
                </h4>
                <button className="link small" onClick={() => selectAll(list)}>
                  {allOf(list) ? a.selectNone : a.selectAll}
                </button>
              </div>
              {list.map((f) => row(f, "check"))}
            </section>
          ))}

          {groups.needs.length > 0 && (
            <section className="scan-group">
              <h4>
                {a.groupNeeds(groups.needs.length)} <Hint text={a.groupNeedsHint} />
              </h4>
              {groups.needs.map((f) => row(f, "finder"))}
            </section>
          )}

          {groups.cloud.length > 0 && (
            <details className="scan-group">
              <summary>
                {a.groupCloud(groups.cloud.length)} <Hint text={a.groupCloudHint} />
              </summary>
              {groups.cloud.map((f) => row(f, "check", "cloud"))}
            </details>
          )}

          {groups.registry.length > 0 && (
            <details className="scan-group">
              <summary>
                {a.groupRegistry(groups.registry.length)} <Hint text={a.groupRegistryHint} />
              </summary>
              {groups.registry.map((f) => row(f, "none"))}
            </details>
          )}

          {groups.leftover.length > 0 && (
            <details className="scan-group">
              <summary>
                {a.groupLeftover(groups.leftover.length)} <Hint text={a.groupLeftoverHint} />
              </summary>
              {groups.leftover.map((f) => row(f, "check", "leftover"))}
            </details>
          )}

          {groups.added.length > 0 && (
            <details className="scan-group">
              <summary>{a.groupAdded(groups.added.length)}</summary>
              {groups.added.map((f) => row(f, "added"))}
            </details>
          )}
        </>
      )}

      {selected.size > 0 && (
        <div className="scan-foot">
          <span>{a.selected(selected.size)}</span>
          <Button kind="primary" icon="plus" onClick={addSelected} busyText={a.adding}>
            {a.addToLudonimbus}
          </Button>
        </div>
      )}
    </div>
  );
}

/** An emulator's own icon (from its program), or its first letter. */
function EmuLogo({ src, name }: { src: string | null; name: string }) {
  const [failed, setFailed] = useState(false);
  return src && !failed ? <img className="src-logo" src={src} alt="" width={18} height={18} onError={() => setFailed(true)} /> : <span className="emu-letter">{name.slice(0, 1)}</span>;
}
