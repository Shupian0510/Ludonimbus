import { useEffect, useMemo, useRef, useState } from "react";
import "../addGame.css";
import { api, errorText, Found, Overview, StatusReport, SteamAccount } from "../api";
import { bytes } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { scene, SCENE_ADD, sceneIs } from "../scene";
import { Group, groupOf, onPlatform, Scan, ScanAside, steamable, SteamOffer, useScan, useSelection } from "./addScan";
import { EmulatorGames, PcGame, SavesOnly } from "./AddManual";
import { NewGameSetup } from "./NewGameSetup";
import { PlatformsTab, PlatformTag } from "./Platforms";
import { Stat } from "./kit";
import { RowIcon } from "./SteamGames";
import { Badge, Button, Empty, Hint, Icon, Modal, Spinner } from "./ui";

const BIG_SAVES = 200 * 1024 * 1024;

/**
 * What 「添加游戏」 is for: choosing the games whose saves Ludonimbus
 * manages, which the Games page then lists. Three kinds of games, a tab
 * each, with what is usually set for that kind as they are added:
 * - 平台游戏: what Steam, Xbox, Epic, GOG… installed (Platforms.tsx): a
 *   Steam game is backed up or synced, any other can go into Steam too;
 * - 模拟器游戏: pick the emulator, tick its games that have saves, give
 *   each its game file to start it (and so put it in Steam);
 * - 其他游戏: recomps, games of no platform, saves Ludusavi found, folders
 *   scanned, a program or a game's folder picked by hand, saves alone.
 * One game added: what's left to set for it (NewGameSetup.tsx). Saves the
 * cloud already has are not added here: they are the grey cards of the save
 * library, restored from their page.
 */
type Tab = "platforms" | "emulators" | "others";

export function AddGame({
  overview,
  checks,
  onClose,
  onAdded,
  onChanged,
  onShowGames,
}: {
  overview: Overview;
  /** Each game's last check (a game just added: its saves here). */
  checks?: Record<string, StatusReport>;
  onClose: () => void;
  /** Done with one game: close and open it. */
  onAdded: (key: string) => void;
  /** Games added (the dialog stays open): the app reads the library again and looks at them. */
  onChanged: (keys: string[]) => void | Promise<void>;
  /** A platform's games: close and show them on the Games page. */
  onShowGames: (platform: string) => void;
}) {
  const t = useT();
  const a = t.addGame;
  const [tab, setTab] = useState<Tab>(SCENE_ADD[scene() ?? ""] ?? "platforms");
  const scan = useScan(onChanged, overview);
  const { start } = scan;
  useEffect(() => {
    if (tab === "platforms" || tab === "others") start();
  }, [tab, start]);
  // Browser preview (docs screenshots): the setup of a game just added.
  const [setup, setSetup] = useState<string | null>(() => (sceneIs("add-game-setup") ? (overview.games.find((g) => !g.store && !g.steam && g.exe)?.key ?? null) : null));
  /** An emulator's program picked under 其他游戏: its games, under 模拟器游戏. */
  const [emu, setEmu] = useState<{ exe: string; notice: string } | undefined>(() =>
    sceneIs("add-game-emulator-games") ? { exe: "C:\\Users\\me\\Desktop\\Switch\\ryujinx\\Ryujinx.exe", notice: msg().addGame.emuNotice("Ryujinx") } : undefined,
  );

  /** One game added by hand: the app looks at it, and what's left to set for it shows. */
  const addedOne = (key: string) => {
    void onChanged([key]);
    setSetup(key);
  };
  /** One game added from a scan's list (the scan told the app already). */
  const addedFromList = (key: string) => setSetup(key);

  const tabs: Array<[Tab, string, string]> = [
    ["platforms", "library", a.tabPlatforms],
    ["emulators", "play", a.tabEmulators],
    ["others", "dev-desktop", a.tabOthers],
  ];
  const scanning = tab === "platforms" || tab === "others";
  return (
    <Modal title={t.library.add} onClose={onClose} wide>
      {setup && (
        <NewGameSetup
          key={setup}
          gameKey={setup}
          overview={overview}
          check={checks?.[setup]}
          onChanged={(keys) => {
            // Put into Steam from here: no longer offered for Steam above the list.
            scan.setRecent((r) => r.map((x) => (keys.includes(x.key) ? { ...x, steamable: false } : x)));
            return onChanged(keys);
          }}
          onMore={() => setSetup(null)}
          onDone={() => onAdded(setup)}
        />
      )}
      {/* Kept while a game's setup shows: back to the same list, the same platform. */}
      <div hidden={!!setup}>
        <div className="tabs tabs-tight">
          {tabs.map(([id, icon, label]) => (
            <button key={id} className={tab === id ? "on" : ""} onClick={() => setTab(id)}>
              <Icon name={icon} size={16} /> {label}
            </button>
          ))}
          {/* What the tab in front is for. */}
          <Hint text={{ platforms: a.platformsIntro, emulators: a.emulatorsIntro, others: a.othersIntro }[tab]} />
        </div>
        {scanning && scan.aside ? (
          <ScanAside scan={scan} onAdded={addedFromList} />
        ) : (
          <>
            {tab === "platforms" && <PlatformsTab scan={scan} overview={overview} onShow={onShowGames} onOpen={onAdded} onAddedOne={addedFromList} />}
            {tab === "others" && (
              <OtherGames
                scan={scan}
                onOpen={onAdded}
                onAdded={addedOne}
                onAddedFromList={addedFromList}
                onEmulator={(exe, name) => {
                  setEmu({ exe, notice: a.emuNotice(name) });
                  setTab("emulators");
                }}
                onTab={setTab}
              />
            )}
          </>
        )}
        {tab === "emulators" && <EmulatorGames key={emu?.exe ?? ""} overview={overview} startExe={emu?.exe} notice={emu?.notice} onAdded={addedOne} onChanged={onChanged} />}
      </div>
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

// ---------------------------------------------------------------------------
// 其他游戏: recomps, games of no platform, saves Ludusavi found, folders
// scanned; a program, a game's folder or saves alone picked by hand.

type OtherMode = { name: "list" } | { name: "pc"; initial?: "file" | "folder" } | { name: "saves" };

function OtherGames({
  scan,
  onOpen,
  onAdded,
  onAddedFromList,
  onEmulator,
  onTab,
}: {
  scan: Scan;
  onOpen: (key: string) => void;
  onAdded: (key: string) => void;
  onAddedFromList: (key: string) => void;
  onEmulator: (exe: string, name: string) => void;
  onTab: (tab: Tab) => void;
}) {
  const [mode, setMode] = useState<OtherMode>(() => (sceneIs("add-game-file") ? { name: "pc" } : { name: "list" }));
  const back = () => setMode({ name: "list" });
  const added = (key: string) => {
    back();
    onAdded(key);
  };
  if (mode.name === "pc") return <PcGame key={mode.initial ?? "pc"} initial={mode.initial} onBack={back} onAdded={added} onEmulator={onEmulator} />;
  if (mode.name === "saves") return <SavesOnly onBack={back} onAdded={added} />;
  return <ScanLocal scan={scan} onOpen={onOpen} onAddedOne={onAddedFromList} onMode={setMode} onTab={onTab} />;
}

function ScanLocal({
  scan,
  onOpen,
  onAddedOne,
  onMode,
  onTab,
}: {
  scan: Scan;
  onOpen: (key: string) => void;
  onAddedOne: (key: string) => void;
  onMode: (m: OtherMode) => void;
  onTab: (tab: Tab) => void;
}) {
  const t = useT();
  const a = t.addGame;
  const { quick, ludusavi, library } = scan;
  const [filter, setFilter] = useState("");
  const { selected, setSelected, toggle, allOf, selectAll } = useSelection();

  // Emulator games are 模拟器游戏's, platform games 平台游戏's.
  const items = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return scan.all
      .filter((f) => !onPlatform(f) && !f.emulator)
      .filter((f) => !q || f.name.toLowerCase().includes(q))
      .sort((x, y) => x.name.localeCompare(y.name, currentLang()));
  }, [scan.all, filter]);
  const platformGames = useMemo(() => scan.all.filter((f) => onPlatform(f)).length, [scan.all]);
  const emulatorGames = useMemo(() => scan.all.filter((f) => !onPlatform(f) && f.emulator && groupOf(f, library) !== "added").length, [scan.all, library]);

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
    const done = await scan.add(list);
    if (list.length === 1 && done.length === 1) onAddedOne(done[0].key);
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

  const found = items.length;

  return (
    <div className="add-list scan">
      {/* By hand: what the user has (its program or game file, its folder, saves alone), or a folder to scan. */}
      <div className="ag-hand">
        <Button small icon="dev-desktop" onClick={() => onMode({ name: "pc", initial: "file" })}>
          {a.pickProgramOrFile}
        </Button>
        <Button small icon="folder" onClick={() => onMode({ name: "pc", initial: "folder" })}>
          {a.pickGameFolder}
        </Button>
        <Button small icon="file" onClick={() => onMode({ name: "saves" })}>
          {a.choiceSaves}
        </Button>
        <Button small icon="search" onClick={scan.scanFolder}>
          {a.scanFolder}
        </Button>
        <Hint text={a.handHint} />
      </div>
      {(platformGames > 0 || emulatorGames > 0) && (
        <div className="ag-elsewhere">
          {platformGames > 0 && (
            <button className="link small" onClick={() => onTab("platforms")}>
              <Icon name="library" size={14} /> {a.toPlatforms}
            </button>
          )}
          {emulatorGames > 0 && (
            <button className="link small" onClick={() => onTab("emulators")}>
              <Icon name="play" size={14} /> {a.toEmulators(emulatorGames)}
            </button>
          )}
        </div>
      )}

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

          {groups.ready.length > 0 && (
            <section className="scan-group">
              <div className="row space">
                <h4>
                  {a.groupReady(groups.ready.length)} <Hint text={a.groupReadyHint} />
                </h4>
                <button className="link small" onClick={() => selectAll(groups.ready)}>
                  {allOf(groups.ready) ? a.selectNone : a.selectAll}
                </button>
              </div>
              {groups.ready.map((f) => row(f, "check"))}
            </section>
          )}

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
